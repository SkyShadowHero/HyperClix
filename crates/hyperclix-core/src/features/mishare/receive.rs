//! MiShare inbound file transfer over an authenticated SDK channel.
use std::{
    collections::{BTreeMap, HashSet},
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, bail, ensure};
use tokio::{
    fs::{self, File, OpenOptions},
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, SeekFrom},
    net::{TcpListener, TcpStream},
    sync::{broadcast, mpsc},
    task::JoinSet,
    time::{Instant, timeout},
};
use uuid::Uuid;

use super::express::{Control, REPLY_TIMEOUT, Reply, SETUP_TIMEOUT};
use super::{
    FileInfo, MiShare, PC_TRANSFER_SERVICE, TRANSFER_SERVICE, TaskContext, TransferEvent,
    TransferSummary, TransferredFile, safe_name, task_directory,
};
use crate::{
    LinkKind, Result,
    protocol::messages::{
        express::{self, FileChunk},
        mishare::{self, FileSendRequestBody, TAG_COMPLETE, TAG_REQUEST},
    },
    session::{Channel, ChannelEvent},
};
use prost::Message as _;

const LANES: u8 = 8;
const MAX_TCP_BODY: usize = 16 * 1024 * 1024;

impl MiShare {
    pub(super) async fn receive(
        &self,
        destination: PathBuf,
        context: &TaskContext,
    ) -> Result<TransferSummary> {
        context.emit(TransferEvent::WaitingForIncoming);
        let channel = tokio::select! {
            value = self.session.accept_channel(PC_TRANSFER_SERVICE) => value?,
            value = self.session.accept_channel(TRANSFER_SERVICE) => value?,
            _ = context.cancelled() => anyhow::bail!("file receive cancelled"),
        };
        tracing::info!(
            "[mishare receive] session={} claimed incoming SDK channel: service={} link={} channel={}",
            self.session.log_id(),
            channel.service(),
            channel.link_kind(),
            channel.id()
        );
        let result = if matches!(channel.link_kind(), LinkKind::Lan | LinkKind::Direct) {
            self.receive_express(channel.clone(), destination, context)
                .await
        } else {
            Err(anyhow::anyhow!(
                "MiShare requires a LAN or Wi-Fi Direct link (current: {})",
                channel.link_kind()
            ))
        };
        let _ = channel.close().await;
        result
    }

    async fn receive_express(
        &self,
        channel: Channel,
        destination: PathBuf,
        context: &TaskContext,
    ) -> Result<TransferSummary> {
        let mut control = Control::new(channel.clone());
        let mut allowed_peers = Vec::new();
        for ip in [channel.peer_ip(), self.session.primary_peer_ip()] {
            if !ip.is_unspecified() && !allowed_peers.contains(&ip) {
                allowed_peers.push(ip);
            }
        }
        let mut local_proxies = vec![Ipv4Addr::LOCALHOST];
        for ip in [channel.local_ip(), self.session.local_ip()] {
            if !ip.is_unspecified() && !local_proxies.contains(&ip) {
                local_proxies.push(ip);
            }
        }
        if let Ok(interfaces) = crate::discovery::interfaces() {
            for iface in interfaces {
                if !iface.address.is_unspecified() && !local_proxies.contains(&iface.address) {
                    local_proxies.push(iface.address);
                }
            }
        }
        let mut lanes = ReceiveLanes::start(
            &channel,
            channel.local_ip(),
            &allowed_peers,
            &local_proxies,
            context,
        )
        .await?;
        let offer = control.wait_message(TAG_REQUEST, context).await?;
        let request = FileSendRequestBody::decode(offer.body())?;
        let request_id = request.request_id();
        let files: Vec<FileInfo> = request.files.into_iter().map(FileInfo::from).collect();
        let result = receive_express_task(
            &mut control,
            &mut lanes,
            &destination,
            request_id,
            &files,
            context,
        )
        .await;
        if result.is_err() {
            let cancel = mishare::cancel_request(request_id);
            let _ = timeout(Duration::from_secs(1), control.send_bytes(&cancel)).await;
        }
        result
    }
}

async fn receive_express_task(
    control: &mut Control,
    lanes: &mut ReceiveLanes,
    destination: &Path,
    request_id: i32,
    offer_files: &[FileInfo],
    context: &TaskContext,
) -> Result<TransferSummary> {
    let count = offer_files.len();
    ensure!(count != 0, "phone did not send a regular file transfer task");
    let total = offer_files
        .iter()
        .try_fold(0u64, |total, file| total.checked_add(file.size))
        .context("file manifest total size overflow")?;
    let mut remaining: BTreeMap<_, _> = offer_files
        .iter()
        .map(|info| (info.id.as_str(), info))
        .collect();
    ensure!(remaining.len() == count, "phone file manifest contains duplicate file IDs");
    let directory = task_directory(destination)?;
    fs::create_dir_all(destination).await?;
    fs::create_dir(&directory).await?;
    context.emit(TransferEvent::Offer(offer_files.to_vec()));
    control
        .send_bytes(&mishare::request_response(request_id))
        .await?;
    let mut transferred = 0;
    let mut files = Vec::with_capacity(count);
    let mut filenames = HashSet::new();
    while !remaining.is_empty() {
        let Reply::StreamSend { id, length, tag } = control
            .next(context, Instant::now() + REPLY_TIMEOUT)
            .await?
        else {
            bail!("phone did not send expected MiExpress file stream");
        };
        let info = remaining
            .remove(tag.as_str())
            .context("file stream not found in accepted manifest")?;
        ensure!(
            length == -1 || u64::try_from(length).ok() == Some(info.size),
            "file stream size does not match manifest"
        );
        let filename = safe_name(&info.name);
        let mut selected = filename.clone();
        let mut suffix = 1;
        while !filenames.insert(selected.clone()) {
            suffix += 1;
            selected = format!("{suffix}-{filename}");
        }
        let path = directory.join(selected);
        let temporary = directory.join(format!(".{}.partial", Uuid::new_v4()));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .await?;
        let mut receiver = FileReceiver {
            file,
            id,
            size: info.size,
            written: 0,
            eof: false,
            ranges: BTreeMap::new(),
        };
        let result = async {
            control.begin_receive(id).await?;
            let mut last_progress = Instant::now();
            while !receiver.complete() {
                let chunk = tokio::select! {
                    chunk = lanes.chunks.recv() => chunk.context("MiExpress TCP receiver ended")??,
                    event = control.next(context, Instant::now() + REPLY_TIMEOUT) => {
                        let _ = event?;
                        bail!("unexpected MiExpress control message received during file transfer");
                    }
                };
                let written = receiver.write_chunk(chunk).await?;
                transferred += written;
                if last_progress.elapsed() >= Duration::from_millis(80) || receiver.complete() {
                    context.emit(TransferEvent::Progress {
                        filename: info.name.clone(),
                        transferred,
                        total,
                        file_index: files.len() + 1,
                        file_count: count,
                    });
                    last_progress = Instant::now();
                }
            }
            receiver.file.flush().await?;
            drop(receiver);
            fs::rename(&temporary, &path).await?;
            control.end_receive(id).await
        }
        .await;
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary).await;
            return Err(error);
        }
        let file = TransferredFile {
            info: info.clone(),
            path,
        };
        context.emit(TransferEvent::FileComplete(file.clone()));
        files.push(file);
    }
    control.wait_message(TAG_COMPLETE, context).await?;
    control
        .send_bytes(&mishare::complete_response(request_id))
        .await?;
    // Give the sender time to receive FileSendCompleteResponse over KCP and
    // close the channel cleanly before we send LogicalClose.
    control.wait_peer_close(Duration::from_secs(2)).await;
    Ok(TransferSummary {
        files,
        bytes: transferred,
    })
}

struct FileReceiver {
    file: File,
    id: i32,
    size: u64,
    written: u64,
    eof: bool,
    ranges: BTreeMap<u64, u64>,
}

impl FileReceiver {
    fn complete(&self) -> bool {
        self.eof && self.written == self.size
    }

    async fn write_chunk(&mut self, chunk: FileChunk) -> Result<u64> {
        ensure!(chunk.id == self.id, "MiExpress file stream ID mismatch");
        let count = chunk.data.len() as u64;
        if count == 0 {
            ensure!(
                chunk.offset == self.size,
                "MiExpress file EOF offset does not match manifest"
            );
            self.eof = true;
            return Ok(0);
        }
        let end = chunk
            .offset
            .checked_add(count)
            .context("MiExpress file offset overflow")?;
        ensure!(end <= self.size, "MiExpress file chunk exceeds declared size");
        self.record_range(chunk.offset, end)?;
        self.file.seek(SeekFrom::Start(chunk.offset)).await?;
        self.file.write_all(&chunk.data).await?;
        self.written += count;
        Ok(count)
    }

    // Parallel TCP lanes can deliver EOF before another lane's final data.
    fn record_range(&mut self, mut start: u64, mut end: u64) -> Result<()> {
        if let Some((&previous, &stop)) = self.ranges.range(..=start).next_back() {
            ensure!(stop <= start, "overlapping MiExpress file chunks");
            if stop == start {
                self.ranges.remove(&previous);
                start = previous;
            }
        }
        if let Some((&next, &stop)) = self.ranges.range(start..).next() {
            ensure!(end <= next, "overlapping MiExpress file chunks");
            if end == next {
                self.ranges.remove(&next);
                end = stop;
            }
        }
        self.ranges.insert(start, end);
        Ok(())
    }
}

struct ReceiveLanes {
    chunks: mpsc::Receiver<Result<FileChunk>>,
    _readers: JoinSet<()>,
}

impl ReceiveLanes {
    async fn start(
        channel: &Channel,
        local: Ipv4Addr,
        allowed_peers: &[Ipv4Addr],
        local_proxies: &[Ipv4Addr],
        context: &TaskContext,
    ) -> Result<Self> {
        ensure!(!channel.is_closed(), "MiExpress control channel closed");
        let mut channel_events = channel.subscribe();
        // Bind wildcard IPv4 while restricting accepted peers to this session's
        // authenticated IPv4 routes (plus local host addresses for transparent
        // proxies such as Mihomo/Clash auto-redirect on P2P interfaces). Every
        // TCP chunk is still AES-128-GCM authenticated with the ephemeral key.
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
        let key = rand::random::<[u8; 16]>();
        let port = listener.local_addr()?.port();
        channel.send(&express::handshake(port, LANES, &key)).await?;
        tracing::info!(
            "[mishare receive] MiExpress TCP handshake sent: local={local}:{port} peers={allowed_peers:?} link={} lanes={LANES}",
            channel.link_kind()
        );
        let (tx, chunks) = mpsc::channel(usize::from(LANES));
        let mut readers = JoinSet::new();
        let setup = async {
            while readers.len() < LANES.into() {
                let (stream, remote) = listener.accept().await?;
                let direct_peer = allowed_peers
                    .iter()
                    .any(|peer| IpAddr::V4(*peer) == remote.ip());
                let local_proxy = local_proxies
                    .iter()
                    .any(|addr| IpAddr::V4(*addr) == remote.ip());
                if !direct_peer && !local_proxy {
                    tracing::warn!(
                        "[mishare receive] ignoring unexpected MiExpress TCP peer: remote={remote} expected={allowed_peers:?}"
                    );
                    continue;
                }
                if readers.is_empty() {
                    if direct_peer {
                        tracing::info!(
                            "[mishare receive] MiExpress TCP first lane accepted: local={:?} remote={remote}",
                            stream.local_addr().ok()
                        );
                    } else {
                        tracing::info!(
                            "[mishare receive] MiExpress TCP first lane accepted via local transparent proxy: local={:?} remote={remote} peers={allowed_peers:?}",
                            stream.local_addr().ok()
                        );
                    }
                }
                let _ = stream.set_nodelay(true);
                let tx = tx.clone();
                readers.spawn(async move {
                    if let Err(error) = read_lane(stream, &key, &tx).await {
                        let _ = tx.send(Err(error)).await;
                    }
                });
            }
            Ok::<_, std::io::Error>(())
        };
        tokio::select! {
            _ = context.cancelled() => bail!("file transfer task cancelled"),
            reason = wait_channel_closed(&mut channel_events) => {
                bail!("control channel closed while waiting for phone to connect MiExpress TCP channel: {reason}");
            }
            result = timeout(SETUP_TIMEOUT, setup) => result.context("timed out waiting for phone to connect MiExpress TCP channel")??,
        }
        tracing::info!("[mishare receive] MiExpress TCP connected: lanes={LANES}");
        Ok(Self {
            chunks,
            _readers: readers,
        })
    }
}

async fn wait_channel_closed(events: &mut broadcast::Receiver<ChannelEvent>) -> String {
    loop {
        match events.recv().await {
            Ok(ChannelEvent::Closed(reason)) => return reason,
            Ok(ChannelEvent::Data(_)) | Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(broadcast::error::RecvError::Closed) => return "channel event stream closed".into(),
        }
    }
}

async fn read_lane(
    mut stream: TcpStream,
    key: &[u8; 16],
    tx: &mpsc::Sender<Result<FileChunk>>,
) -> Result<()> {
    let mut header = [0; 10];
    while stream.read(&mut header[..1]).await? != 0 {
        stream.read_exact(&mut header[1..]).await?;
        let length = u32::from_be_bytes(header[6..].try_into()?) as usize;
        ensure!(
            (30..=MAX_TCP_BODY).contains(&length),
            "invalid MiExpress TCP packet length"
        );
        let mut body = vec![0; length];
        stream.read_exact(&mut body).await?;
        let chunk = express::decode_tcp(key, &body)?;
        if tx.send(Ok(chunk)).await.is_err() {
            break;
        }
    }
    Ok(())
}
