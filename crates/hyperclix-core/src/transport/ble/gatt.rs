//! Direct unprivileged L2CAP ATT (`CID=4`) BLE GATT client for Lyra.
//!
//! Bypasses `org.bluez.Device1.Connect()` completely so BlueZ never probes
//! unrelated protected Android GATT profiles or triggers Bluetooth SMP pairing.
//! The Lyra GATT write characteristic and CCCD do not require link-layer
//! encryption or bonding, and expect ATT Exchange MTU *before* enabling the
//! notification CCCD.

use super::{BleDevice, frame as ble_frame};
use crate::Result;
use anyhow::{Context, bail, ensure};
use std::{
    collections::VecDeque,
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{Interest, unix::AsyncFd},
    sync::{Mutex as AsyncMutex, mpsc, oneshot, watch},
};

const AF_BLUETOOTH: libc::c_int = 31;
const BTPROTO_L2CAP: libc::c_int = 0;
const SOL_BLUETOOTH: libc::c_int = 274;
const BT_SECURITY: libc::c_int = 4;
const BT_SECURITY_LOW: u8 = 1;
const L2CAP_CID_ATT: u16 = 4;
const BDADDR_LE_PUBLIC: u8 = 0x01;
const BDADDR_LE_RANDOM: u8 = 0x02;

const CLIENT_RX_MTU: u16 = 517;
const ATT_ERROR_RSP: u8 = 0x01;
const ATT_EXCHANGE_MTU_REQ: u8 = 0x02;
const ATT_EXCHANGE_MTU_RSP: u8 = 0x03;
const ATT_FIND_INFO_REQ: u8 = 0x04;
const ATT_FIND_INFO_RSP: u8 = 0x05;
const ATT_READ_BY_TYPE_REQ: u8 = 0x08;
const ATT_READ_BY_TYPE_RSP: u8 = 0x09;
const ATT_READ_BY_GROUP_TYPE_REQ: u8 = 0x10;
const ATT_READ_BY_GROUP_TYPE_RSP: u8 = 0x11;
const ATT_WRITE_REQ: u8 = 0x12;
const ATT_WRITE_RSP: u8 = 0x13;
const ATT_HANDLE_VALUE_NTF: u8 = 0x1B;
const ATT_HANDLE_VALUE_IND: u8 = 0x1D;
const ATT_HANDLE_VALUE_CFM: u8 = 0x1E;
const ATT_WRITE_CMD: u8 = 0x52;

const ATT_ERR_REQ_NOT_SUPPORTED: u8 = 0x06;
const ATT_ERR_ATTRIBUTE_NOT_FOUND: u8 = 0x0A;

const UUID_PRIMARY_SERVICE: u16 = 0x2800;
const UUID_CHARACTERISTIC: u16 = 0x2803;
const UUID_CCCD: u16 = 0x2902;
const UUID_LYRA_SERVICE_16: u16 = 0xFCC0;

const fn uuid128_le(hi: u64, lo: u64) -> [u8; 16] {
    let be = [
        (hi >> 56) as u8,
        (hi >> 48) as u8,
        (hi >> 40) as u8,
        (hi >> 32) as u8,
        (hi >> 24) as u8,
        (hi >> 16) as u8,
        (hi >> 8) as u8,
        hi as u8,
        (lo >> 56) as u8,
        (lo >> 48) as u8,
        (lo >> 40) as u8,
        (lo >> 32) as u8,
        (lo >> 24) as u8,
        (lo >> 16) as u8,
        (lo >> 8) as u8,
        lo as u8,
    ];
    [
        be[15], be[14], be[13], be[12], be[11], be[10], be[9], be[8], be[7], be[6], be[5], be[4],
        be[3], be[2], be[1], be[0],
    ]
}

// Lyra BLE GATT UUIDs in ATT little-endian wire byte order.
const LYRA_SERVICE_BASE_LE: [u8; 16] = uuid128_le(0x0000_fcc0_0000_1000, 0x8000_0080_5f9b_34fb);
const LYRA_SERVICE_ALT_LE: [u8; 16] = uuid128_le(0x0000_fcc0_36a2_11ea, 0x8467_484d_7e99_a198);
const LYRA_WRITE_LE: [u8; 16] = uuid128_le(0x0000_0001_09da_4bed, 0x9652_f507_366f_cfc5);
const LYRA_NOTIFY_LE: [u8; 16] = uuid128_le(0x0000_0002_09da_4bed, 0x9652_f507_366f_cfc5);

#[repr(C)]
struct SockAddrL2 {
    l2_family: libc::sa_family_t,
    l2_psm: u16,
    l2_bdaddr: [u8; 6],
    l2_cid: u16,
    l2_bdaddr_type: u8,
}

#[repr(C)]
struct BtSecurity {
    level: u8,
    key_size: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum GattUuid {
    Uuid16(u16),
    Uuid128([u8; 16]),
}

impl GattUuid {
    fn is_lyra_service(&self) -> bool {
        matches!(
            self,
            Self::Uuid16(UUID_LYRA_SERVICE_16)
                | Self::Uuid128(LYRA_SERVICE_BASE_LE | LYRA_SERVICE_ALT_LE)
        )
    }
}

struct PrimaryService {
    start: u16,
    end: u16,
    uuid: GattUuid,
}

struct LyraHandles {
    write_handle: u16,
    write_props: u8,
    notify_handle: u16,
    cccd_handle: u16,
}

struct AttSocket {
    fd: AsyncFd<OwnedFd>,
}

impl AttSocket {
    async fn connect(device: &BleDevice, deadline: tokio::time::Instant) -> Result<Self> {
        let peer_bdaddr = parse_bdaddr(&device.address)
            .with_context(|| format!("invalid phone Bluetooth address {:?}", device.address))?;
        let peer_type = bdaddr_type(&device.address_type);
        let (local_bdaddr, local_type) = if device.adapter_address.is_empty() {
            ([0u8; 6], BDADDR_LE_PUBLIC)
        } else {
            (
                parse_bdaddr(&device.adapter_address).unwrap_or([0u8; 6]),
                bdaddr_type_adapter(&device.adapter_address_type),
            )
        };

        let mut last_error = None;
        for attempt in 1..=3 {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            ensure!(!remaining.is_zero(), "timed out connecting to phone BLE ATT");
            match connect_once(local_bdaddr, local_type, peer_bdaddr, peer_type, remaining).await {
                Ok(fd) => {
                    tracing::info!(
                        "[nearby] L2CAP ATT connected (no pairing): peer={} type={} paired={} attempt={attempt}",
                        device.address,
                        device.address_type,
                        device.paired,
                    );
                    return Ok(Self { fd });
                }
                Err(error) => {
                    let raw = error.raw_os_error();
                    let retryable = matches!(
                        raw,
                        Some(libc::EBUSY | libc::EAGAIN | libc::ECONNABORTED | libc::EHOSTDOWN)
                    );
                    tracing::warn!(
                        "[nearby] L2CAP ATT connect attempt {attempt} failed: peer={} type={} paired={} err={error} (errno={raw:?})",
                        device.address,
                        device.address_type,
                        device.paired,
                    );
                    if matches!(raw, Some(libc::EADDRINUSE | libc::EISCONN)) {
                        bail!(
                            "Bluetooth ATT channel is already in use by the system (errno={raw:?}); if the phone was previously paired or connected, remove it from system Bluetooth settings and retry"
                        );
                    }
                    last_error = Some(error);
                    if !retryable || attempt == 3 {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(350)).await;
                }
            }
        }
        let error = last_error
            .unwrap_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "BLE L2CAP ATT connection timed out"));
        Err(anyhow::Error::new(error).context(format!(
            "unpaired L2CAP ATT connection to phone {} ({}) failed",
            device.address, device.address_type
        )))
    }

    async fn send_pdu(&self, pdu: &[u8]) -> Result<()> {
        self.fd
            .async_io(Interest::WRITABLE, |fd| {
                let n = unsafe { libc::send(fd.as_raw_fd(), pdu.as_ptr().cast(), pdu.len(), 0) };
                if n < 0 {
                    Err(io::Error::last_os_error())
                } else if n as usize != pdu.len() {
                    Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "short L2CAP ATT PDU send",
                    ))
                } else {
                    Ok(())
                }
            })
            .await
            .context("send L2CAP ATT PDU")
    }

    async fn recv_pdu(&self, buf: &mut [u8]) -> Result<usize> {
        let n = self
            .fd
            .async_io(Interest::READABLE, |fd| {
                let n =
                    unsafe { libc::recv(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
                if n < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(n as usize)
                }
            })
            .await
            .context("recv L2CAP ATT PDU")?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "phone disconnected BLE transport",
            )
            .into());
        }
        Ok(n)
    }

    /// Answer server-initiated ATT requests immediately so Android never hits a
    /// 30-second ATT transaction timeout and drops the LE ACL link.
    async fn handle_peer_request(&self, pdu: &[u8]) -> Result<bool> {
        let Some(&opcode) = pdu.first() else {
            return Ok(false);
        };
        match opcode {
            ATT_EXCHANGE_MTU_REQ => {
                let [lo, hi] = CLIENT_RX_MTU.to_le_bytes();
                self.send_pdu(&[ATT_EXCHANGE_MTU_RSP, lo, hi]).await?;
                tracing::debug!(
                    "[nearby] answered peer ATT Exchange MTU Request with {CLIENT_RX_MTU}"
                );
                Ok(true)
            }
            ATT_HANDLE_VALUE_IND => {
                self.send_pdu(&[ATT_HANDLE_VALUE_CFM]).await?;
                Ok(false)
            }
            0x04 | 0x06 | 0x08 | 0x0A | 0x0C | 0x0E | 0x10 | 0x12 | 0x16 | 0x18 => {
                self.send_pdu(&[ATT_ERROR_RSP, opcode, 0, 0, ATT_ERR_REQ_NOT_SUPPORTED])
                    .await?;
                tracing::debug!("[nearby] rejected unsolicited peer ATT request 0x{opcode:02x}");
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    async fn request(
        &self,
        req: &[u8],
        expected_rsp: u8,
    ) -> Result<std::result::Result<Vec<u8>, (u8, u16, u8)>> {
        self.send_pdu(req).await?;
        let mut buf = [0u8; 1024];
        loop {
            let n = self.recv_pdu(&mut buf).await?;
            let pdu = &buf[..n];
            if self.handle_peer_request(pdu).await? {
                continue;
            }
            if pdu[0] == expected_rsp {
                return Ok(Ok(pdu.to_vec()));
            }
            if pdu[0] == ATT_ERROR_RSP && pdu.len() >= 5 && pdu[1] == req[0] {
                let handle = u16::from_le_bytes([pdu[2], pdu[3]]);
                return Ok(Err((pdu[1], handle, pdu[4])));
            }
            tracing::debug!(
                "[nearby] ignoring unexpected ATT PDU 0x{:02x} ({n}B) during setup",
                pdu[0]
            );
        }
    }

    async fn exchange_mtu(&self) -> Result<u16> {
        let [lo, hi] = CLIENT_RX_MTU.to_le_bytes();
        match self
            .request(&[ATT_EXCHANGE_MTU_REQ, lo, hi], ATT_EXCHANGE_MTU_RSP)
            .await?
        {
            Ok(rsp) if rsp.len() >= 3 => {
                let server_mtu = u16::from_le_bytes([rsp[1], rsp[2]]);
                Ok(server_mtu.clamp(23, CLIENT_RX_MTU))
            }
            Ok(_) => Ok(23),
            Err((_, _, code)) => {
                tracing::debug!("[nearby] ATT Exchange MTU returned error 0x{code:02x}; using 23");
                Ok(23)
            }
        }
    }

    async fn discover_primary_services(&self) -> Result<Vec<PrimaryService>> {
        let mut services = Vec::new();
        let mut start = 0x0001u16;
        let [t_lo, t_hi] = UUID_PRIMARY_SERVICE.to_le_bytes();
        loop {
            let [s_lo, s_hi] = start.to_le_bytes();
            let req = [
                ATT_READ_BY_GROUP_TYPE_REQ,
                s_lo,
                s_hi,
                0xFF,
                0xFF,
                t_lo,
                t_hi,
            ];
            match self.request(&req, ATT_READ_BY_GROUP_TYPE_RSP).await? {
                Ok(rsp) => {
                    let (batch, next) = parse_primary_services_rsp(&rsp, start)?;
                    services.extend(batch);
                    match next {
                        Some(next_start) => start = next_start,
                        None => break,
                    }
                }
                Err((_, _, ATT_ERR_ATTRIBUTE_NOT_FOUND)) => break,
                Err((_, handle, code)) => {
                    bail!("failed to discover phone GATT primary services: handle=0x{handle:04x} att_err=0x{code:02x}");
                }
            }
        }
        Ok(services)
    }

    async fn discover_lyra_in_service(&self, svc: &PrimaryService) -> Result<Option<LyraHandles>> {
        ensure!(
            svc.start != 0 && svc.end >= svc.start,
            "invalid GATT service handle range 0x{:04x}..=0x{:04x}",
            svc.start,
            svc.end
        );
        let mut chars: Vec<(u16, u8, u16, GattUuid)> = Vec::new();
        let mut start = svc.start;
        let [t_lo, t_hi] = UUID_CHARACTERISTIC.to_le_bytes();
        let [e_lo, e_hi] = svc.end.to_le_bytes();
        while start <= svc.end {
            let [s_lo, s_hi] = start.to_le_bytes();
            let req = [ATT_READ_BY_TYPE_REQ, s_lo, s_hi, e_lo, e_hi, t_lo, t_hi];
            match self.request(&req, ATT_READ_BY_TYPE_RSP).await? {
                Ok(rsp) => {
                    let (batch, next) = parse_characteristics_rsp(&rsp, start, svc.end)?;
                    chars.extend(batch);
                    match next {
                        Some(next_start) => start = next_start,
                        None => break,
                    }
                }
                Err((_, _, ATT_ERR_ATTRIBUTE_NOT_FOUND)) => break,
                Err((_, handle, code)) => {
                    bail!("failed to discover Lyra GATT characteristics: handle=0x{handle:04x} att_err=0x{code:02x}");
                }
            }
        }

        let mut write = None;
        let mut notify = None;
        for (idx, &(_, props, val_handle, ref uuid)) in chars.iter().enumerate() {
            if *uuid == GattUuid::Uuid128(LYRA_WRITE_LE) {
                write = Some((val_handle, props));
            } else if *uuid == GattUuid::Uuid128(LYRA_NOTIFY_LE) {
                let end = chars
                    .get(idx + 1)
                    .map(|&(next_decl, _, _, _)| next_decl.saturating_sub(1))
                    .unwrap_or(svc.end);
                notify = Some((val_handle, end));
            }
        }
        let (Some((write_handle, write_props)), Some((notify_handle, notify_end))) =
            (write, notify)
        else {
            return Ok(None);
        };

        ensure!(notify_handle < 0xFFFF, "invalid Lyra BLE notify characteristic handle");
        let cccd_handle = self
            .find_cccd(notify_handle + 1, notify_end)
            .await?
            .context("phone Lyra BLE notify characteristic missing CCCD (0x2902)")?;
        Ok(Some(LyraHandles {
            write_handle,
            write_props,
            notify_handle,
            cccd_handle,
        }))
    }

    async fn find_cccd(&self, start_handle: u16, end_handle: u16) -> Result<Option<u16>> {
        if start_handle == 0 || start_handle > end_handle {
            return Ok(None);
        }
        let mut start = start_handle;
        let [e_lo, e_hi] = end_handle.to_le_bytes();
        while start <= end_handle {
            let [s_lo, s_hi] = start.to_le_bytes();
            let req = [ATT_FIND_INFO_REQ, s_lo, s_hi, e_lo, e_hi];
            match self.request(&req, ATT_FIND_INFO_RSP).await? {
                Ok(rsp) => {
                    let (found, next) = parse_find_info_rsp(&rsp, start, end_handle)?;
                    if let Some(handle) = found {
                        return Ok(Some(handle));
                    }
                    match next {
                        Some(next_start) => start = next_start,
                        None => break,
                    }
                }
                Err((_, _, ATT_ERR_ATTRIBUTE_NOT_FOUND)) => break,
                Err((_, handle, code)) => {
                    bail!("failed to find Lyra CCCD: handle=0x{handle:04x} att_err=0x{code:02x}");
                }
            }
        }
        Ok(None)
    }

    async fn write_request_sync(&self, handle: u16, value: &[u8]) -> Result<()> {
        let [h_lo, h_hi] = handle.to_le_bytes();
        let mut pdu = Vec::with_capacity(3 + value.len());
        pdu.extend_from_slice(&[ATT_WRITE_REQ, h_lo, h_hi]);
        pdu.extend_from_slice(value);
        match self.request(&pdu, ATT_WRITE_RSP).await? {
            Ok(_) => Ok(()),
            Err((_, err_handle, code)) => {
                bail!("ATT Write failed: handle=0x{err_handle:04x} att_err=0x{code:02x}")
            }
        }
    }
}

async fn connect_once(
    local_bdaddr: [u8; 6],
    local_type: u8,
    peer_bdaddr: [u8; 6],
    peer_type: u8,
    timeout: Duration,
) -> io::Result<AsyncFd<OwnedFd>> {
    let raw_fd = unsafe {
        libc::socket(
            AF_BLUETOOTH,
            libc::SOCK_SEQPACKET | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
            BTPROTO_L2CAP,
        )
    };
    if raw_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw_fd) };

    // Explicitly pin security to BT_SECURITY_LOW (unencrypted, no SMP pairing).
    let sec = BtSecurity {
        level: BT_SECURITY_LOW,
        key_size: 0,
    };
    let rc = unsafe {
        libc::setsockopt(
            fd.as_raw_fd(),
            SOL_BLUETOOTH,
            BT_SECURITY,
            (&sec as *const BtSecurity).cast(),
            std::mem::size_of::<BtSecurity>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        tracing::debug!(
            "[nearby] setsockopt(BT_SECURITY_LOW) returned: {}",
            io::Error::last_os_error()
        );
    }

    let local = SockAddrL2 {
        l2_family: AF_BLUETOOTH as libc::sa_family_t,
        l2_psm: 0,
        l2_bdaddr: local_bdaddr,
        l2_cid: L2CAP_CID_ATT.to_le(),
        l2_bdaddr_type: local_type,
    };
    let rc = unsafe {
        libc::bind(
            fd.as_raw_fd(),
            (&local as *const SockAddrL2).cast(),
            std::mem::size_of::<SockAddrL2>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        return Err(io::Error::last_os_error());
    }

    let remote = SockAddrL2 {
        l2_family: AF_BLUETOOTH as libc::sa_family_t,
        l2_psm: 0,
        l2_bdaddr: peer_bdaddr,
        l2_cid: L2CAP_CID_ATT.to_le(),
        l2_bdaddr_type: peer_type,
    };
    let rc = unsafe {
        libc::connect(
            fd.as_raw_fd(),
            (&remote as *const SockAddrL2).cast(),
            std::mem::size_of::<SockAddrL2>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EINPROGRESS) {
            return Err(err);
        }
    }

    // SAFETY: `OwnedFd` uniquely owns this socket and keeps it valid for the
    // entire lifetime of `AsyncFd`.
    let async_fd = unsafe { AsyncFd::register(fd)? };
    tokio::time::timeout(timeout, async {
        let mut guard = async_fd.writable().await?;
        let mut so_err: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        let rc = unsafe {
            libc::getsockopt(
                async_fd.get_ref().as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_ERROR,
                (&mut so_err as *mut libc::c_int).cast(),
                &mut len,
            )
        };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }
        if so_err != 0 {
            return Err(io::Error::from_raw_os_error(so_err));
        }
        guard.retain_ready();
        Ok::<_, io::Error>(())
    })
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "L2CAP ATT connect timed out"))??;

    Ok(async_fd)
}

fn parse_bdaddr(address: &str) -> Result<[u8; 6]> {
    let parts: Vec<&str> = address.split(':').collect();
    ensure!(parts.len() == 6, "invalid Bluetooth address format: {address:?}");
    let mut out = [0u8; 6];
    for (idx, part) in parts.iter().enumerate() {
        // Linux kernel bdaddr_t is little-endian (reversed octet order).
        out[5 - idx] =
            u8::from_str_radix(part, 16).with_context(|| format!("invalid Bluetooth address octet: {part:?}"))?;
    }
    Ok(out)
}

fn bdaddr_type(address_type: &str) -> u8 {
    match address_type {
        "public" => BDADDR_LE_PUBLIC,
        "random" => BDADDR_LE_RANDOM,
        _ => BDADDR_LE_RANDOM,
    }
}

fn bdaddr_type_adapter(address_type: &str) -> u8 {
    match address_type {
        "random" => BDADDR_LE_RANDOM,
        _ => BDADDR_LE_PUBLIC,
    }
}

struct WriteJob {
    packets: Vec<Vec<u8>>,
    reply: oneshot::Sender<Result<()>>,
}

struct Lease {
    stop: watch::Sender<bool>,
    closed: AtomicBool,
}

impl Lease {
    fn close(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            self.stop.send_replace(true);
            tracing::info!("[nearby] BLE L2CAP ATT transport closed");
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.close();
    }
}

/// Byte transport only. Physical/Logical account authentication belongs above
/// this layer, just as it does above UDP/KCP.
pub struct BleChannel {
    sender: BleSender,
    incoming: mpsc::UnboundedReceiver<Result<Vec<u8>>>,
}

#[derive(Clone)]
pub struct BleSender {
    lease: Arc<Lease>,
    writes: mpsc::Sender<WriteJob>,
    packet_size: usize,
    index: Arc<AsyncMutex<u16>>,
}

impl BleChannel {
    pub async fn open(device: &BleDevice, timeout: Duration) -> Result<Self> {
        let deadline = tokio::time::Instant::now() + timeout;
        let setup = async {
            let att = AttSocket::connect(device, deadline).await?;
            // Exchange MTU *before* subscribing to CCCD; the GATT server requires
            // MTU negotiation to complete before accepting CCCD writes.
            let mtu = att.exchange_mtu().await?;
            let services = att.discover_primary_services().await?;
            tracing::debug!(
                "[nearby] discovered {} primary GATT services on {}",
                services.len(),
                device.address
            );

            let mut handles = None;
            // First inspect known Lyra service UUIDs (0xFCC0 / 0000fcc0-36a2-...),
            // then fall back to remaining 128-bit services without touching values.
            for svc in services.iter().filter(|s| s.uuid.is_lyra_service()) {
                if let Some(found) = att.discover_lyra_in_service(svc).await? {
                    handles = Some(found);
                    break;
                }
            }
            if handles.is_none() {
                for svc in services
                    .iter()
                    .filter(|s| !s.uuid.is_lyra_service() && matches!(s.uuid, GattUuid::Uuid128(_)))
                {
                    if let Some(found) = att.discover_lyra_in_service(svc).await? {
                        handles = Some(found);
                        break;
                    }
                }
            }
            let handles = handles.context("phone did not expose Lyra BLE write/notify characteristics")?;
            let use_write_request = if handles.write_props & 0x08 != 0 {
                true
            } else if handles.write_props & 0x04 != 0 {
                false
            } else {
                bail!(
                    "Lyra BLE write characteristic does not support write (props=0x{:02x})",
                    handles.write_props
                );
            };

            // Subscribe notifications via CCCD (0x01 0x00) without encryption.
            att.write_request_sync(handles.cccd_handle, &[0x01, 0x00])
                .await
                .context("failed to subscribe to phone Lyra BLE notify characteristic")?;

            let packet_size = usize::from(mtu.min(483)).saturating_sub(3);
            ensure!(packet_size > 8, "negotiated ATT MTU ({mtu}) is too small");
            tracing::info!(
                "[nearby] Lyra BLE L2CAP ATT ready (no pairing): mtu={mtu} write=0x{:04x} notify=0x{:04x} cccd=0x{:04x} mode={}",
                handles.write_handle,
                handles.notify_handle,
                handles.cccd_handle,
                if use_write_request {
                    "request"
                } else {
                    "command"
                },
            );

            let (stop, stop_rx) = watch::channel(false);
            let (write_tx, write_rx) = mpsc::channel::<WriteJob>(32);
            let (incoming_tx, incoming_rx) = mpsc::unbounded_channel();
            tokio::spawn(run_att_pump(
                att,
                handles,
                use_write_request,
                write_rx,
                incoming_tx,
                stop_rx,
            ));

            let lease = Arc::new(Lease {
                stop,
                closed: AtomicBool::new(false),
            });
            Ok::<_, anyhow::Error>(Self {
                sender: BleSender {
                    lease,
                    writes: write_tx,
                    packet_size,
                    index: Arc::new(AsyncMutex::new(u16::MAX)),
                },
                incoming: incoming_rx,
            })
        };

        tokio::time::timeout(timeout, setup)
            .await
            .context("unpaired BLE GATT setup timed out")?
    }

    pub fn sender(&self) -> BleSender {
        self.sender.clone()
    }

    pub async fn recv(&mut self) -> Result<Vec<u8>> {
        match self.incoming.recv().await {
            Some(result) => result,
            None => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "BLE L2CAP ATT stream closed",
            )
            .into()),
        }
    }

    pub async fn close(self) -> Result<()> {
        self.sender.lease.close();
        Ok(())
    }

    /// Non-consuming close for `Link`, which only has `&self`.
    pub async fn close_shared(&self) -> Result<()> {
        self.sender.lease.close();
        Ok(())
    }
}

impl BleSender {
    pub async fn send(&self, payload: &[u8]) -> Result<()> {
        ensure!(
            !self.lease.closed.load(Ordering::Acquire),
            "BLE transport is closed"
        );
        let mut index = self.index.lock().await;
        *index = index.wrapping_add(1);
        let packets = ble_frame::pack(payload, *index, self.packet_size)?;
        tracing::info!(
            "[nearby] BLE message send: bytes={} index={} fragments={}",
            payload.len(),
            *index,
            packets.len()
        );
        let (reply_tx, reply_rx) = oneshot::channel();
        self.writes
            .send(WriteJob {
                packets,
                reply: reply_tx,
            })
            .await
            .map_err(|_| anyhow::anyhow!("BLE transport is closed"))?;
        reply_rx
            .await
            .map_err(|_| anyhow::anyhow!("BLE transport closed during write"))?
    }
}

async fn run_att_pump(
    att: AttSocket,
    handles: LyraHandles,
    use_write_request: bool,
    mut write_rx: mpsc::Receiver<WriteJob>,
    incoming_tx: mpsc::UnboundedSender<Result<Vec<u8>>>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let mut assembler = ble_frame::Assembler::default();
    let mut buf = [0u8; 1024];
    struct InFlightWrite {
        queue: VecDeque<Vec<u8>>,
        reply: oneshot::Sender<Result<()>>,
        deadline: tokio::time::Instant,
    }
    let mut in_flight: Option<InFlightWrite> = None;
    let [w_lo, w_hi] = handles.write_handle.to_le_bytes();

    let send_fragment = |opcode: u8, fragment: &[u8]| -> Vec<u8> {
        let mut pdu = Vec::with_capacity(3 + fragment.len());
        pdu.extend_from_slice(&[opcode, w_lo, w_hi]);
        pdu.extend_from_slice(fragment);
        pdu
    };

    loop {
        if *stop_rx.borrow() {
            break;
        }
        let write_timeout = async {
            match &in_flight {
                Some(pending) => tokio::time::sleep_until(pending.deadline).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            _ = stop_rx.changed() => {
                break;
            }
            _ = write_timeout => {
                if let Some(pending) = in_flight.take() {
                    let _ = pending.reply.send(Err(anyhow::anyhow!("timed out waiting for phone BLE ATT write confirmation")));
                }
                let _ = incoming_tx.send(Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "BLE ATT write response timed out",
                ).into()));
                break;
            }
            job = write_rx.recv(), if in_flight.is_none() => {
                let Some(job) = job else {
                    break;
                };
                if !use_write_request {
                    let mut result = Ok(());
                    for fragment in &job.packets {
                        let pdu = send_fragment(ATT_WRITE_CMD, fragment);
                        if let Err(error) = att.send_pdu(&pdu).await {
                            result = Err(error);
                            break;
                        }
                    }
                    let failed = result.is_err();
                    let _ = job.reply.send(result);
                    if failed {
                        let _ = incoming_tx.send(Err(io::Error::new(
                            io::ErrorKind::BrokenPipe,
                            "BLE ATT write command failed",
                        ).into()));
                        break;
                    }
                } else {
                    let mut queue = VecDeque::from(job.packets);
                    match queue.pop_front() {
                        Some(first) => {
                            let pdu = send_fragment(ATT_WRITE_REQ, &first);
                            if let Err(error) = att.send_pdu(&pdu).await {
                                let _ = job.reply.send(Err(error));
                                let _ = incoming_tx.send(Err(io::Error::new(
                                    io::ErrorKind::BrokenPipe,
                                    "BLE ATT write request failed",
                                ).into()));
                                break;
                            }
                            in_flight = Some(InFlightWrite {
                                queue,
                                reply: job.reply,
                                deadline: tokio::time::Instant::now() + Duration::from_secs(10),
                            });
                        }
                        None => {
                            let _ = job.reply.send(Ok(()));
                        }
                    }
                }
            }
            received = att.recv_pdu(&mut buf) => {
                let n = match received {
                    Ok(n) => n,
                    Err(error) => {
                        if let Some(pending) = in_flight.take() {
                            let _ = pending.reply.send(Err(anyhow::anyhow!("BLE connection lost during write: {error:#}")));
                        }
                        let _ = incoming_tx.send(Err(error));
                        break;
                    }
                };
                let pdu = &buf[..n];
                match att.handle_peer_request(pdu).await {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(error) => {
                        if let Some(pending) = in_flight.take() {
                            let _ = pending.reply.send(Err(anyhow::anyhow!("failed to reply to phone ATT request: {error:#}")));
                        }
                        let _ = incoming_tx.send(Err(error));
                        break;
                    }
                }
                match pdu[0] {
                    ATT_HANDLE_VALUE_NTF | ATT_HANDLE_VALUE_IND => {
                        if pdu.len() >= 3
                            && u16::from_le_bytes([pdu[1], pdu[2]]) == handles.notify_handle
                        {
                            match assembler.feed(&pdu[3..]) {
                                Ok(Some(payload)) => {
                                    tracing::info!(
                                        "[nearby] BLE message received: bytes={}",
                                        payload.len()
                                    );
                                    if incoming_tx.send(Ok(payload)).is_err() {
                                        break;
                                    }
                                }
                                Ok(None) => {}
                                Err(error) => {
                                    let _ = incoming_tx.send(Err(error));
                                    break;
                                }
                            }
                        }
                    }
                    ATT_WRITE_RSP => {
                        if let Some(mut pending) = in_flight.take() {
                            if let Some(next) = pending.queue.pop_front() {
                                let pdu = send_fragment(ATT_WRITE_REQ, &next);
                                if let Err(error) = att.send_pdu(&pdu).await {
                                    let _ = pending.reply.send(Err(error));
                                    let _ = incoming_tx.send(Err(io::Error::new(
                                        io::ErrorKind::BrokenPipe,
                                        "BLE ATT write fragment failed",
                                    ).into()));
                                    break;
                                }
                                in_flight = Some(InFlightWrite {
                                    queue: pending.queue,
                                    reply: pending.reply,
                                    deadline: tokio::time::Instant::now() + Duration::from_secs(10),
                                });
                            } else {
                                let _ = pending.reply.send(Ok(()));
                            }
                        }
                    }
                    ATT_ERROR_RSP if pdu.len() >= 5 && pdu[1] == ATT_WRITE_REQ => {
                        let err_handle = u16::from_le_bytes([pdu[2], pdu[3]]);
                        let code = pdu[4];
                        if let Some(pending) = in_flight.take() {
                            let _ = pending.reply.send(Err(anyhow::anyhow!(
                                "write to Lyra BLE characteristic rejected: handle=0x{err_handle:04x} att_err=0x{code:02x}"
                            )));
                        }
                    }
                    other => {
                        tracing::debug!("[nearby] ignoring ATT PDU opcode=0x{other:02x} len={n}");
                    }
                }
            }
        }
    }

    if let Some(pending) = in_flight.take() {
        let _ = pending
            .reply
            .send(Err(anyhow::anyhow!("BLE transport closed")));
    }
    // Best-effort CCCD unsubscribe before dropping the L2CAP fd.
    let [c_lo, c_hi] = handles.cccd_handle.to_le_bytes();
    let _ = tokio::time::timeout(
        Duration::from_millis(150),
        att.send_pdu(&[ATT_WRITE_REQ, c_lo, c_hi, 0x00, 0x00]),
    )
    .await;
}

fn parse_primary_services_rsp(
    rsp: &[u8],
    start: u16,
) -> Result<(Vec<PrimaryService>, Option<u16>)> {
    ensure!(rsp.len() >= 2, "truncated ATT Primary Service response");
    let entry_len = usize::from(rsp[1]);
    ensure!(
        entry_len == 6 || entry_len == 20,
        "unsupported ATT Primary Service entry length {entry_len}"
    );
    let mut batch = Vec::new();
    let mut last_end = 0u16;
    for chunk in rsp[2..].chunks_exact(entry_len) {
        let svc_start = u16::from_le_bytes([chunk[0], chunk[1]]);
        let svc_end = u16::from_le_bytes([chunk[2], chunk[3]]);
        ensure!(
            svc_start >= start && svc_end >= svc_start && svc_end > last_end,
            "phone returned invalid or non-advancing ATT Primary Service handle range 0x{svc_start:04x}..=0x{svc_end:04x}"
        );
        let uuid = if entry_len == 6 {
            GattUuid::Uuid16(u16::from_le_bytes([chunk[4], chunk[5]]))
        } else {
            GattUuid::Uuid128(chunk[4..20].try_into().unwrap())
        };
        last_end = svc_end;
        batch.push(PrimaryService {
            start: svc_start,
            end: svc_end,
            uuid,
        });
    }
    ensure!(!batch.is_empty(), "empty ATT Primary Service response");
    if last_end == 0xFFFF {
        return Ok((batch, None));
    }
    let next = last_end + 1;
    if next <= start {
        bail!("ATT Primary Service handles did not advance (start=0x{start:04x}, end=0x{last_end:04x})");
    }
    Ok((batch, Some(next)))
}

type CharacteristicRow = (u16, u8, u16, GattUuid);

fn parse_characteristics_rsp(
    rsp: &[u8],
    start: u16,
    end: u16,
) -> Result<(Vec<CharacteristicRow>, Option<u16>)> {
    ensure!(rsp.len() >= 2, "truncated ATT Characteristic response");
    let entry_len = usize::from(rsp[1]);
    ensure!(
        entry_len == 7 || entry_len == 21,
        "unsupported ATT Characteristic entry length {entry_len}"
    );
    let mut batch = Vec::new();
    let mut last_decl = 0u16;
    for chunk in rsp[2..].chunks_exact(entry_len) {
        let decl_handle = u16::from_le_bytes([chunk[0], chunk[1]]);
        ensure!(
            decl_handle >= start && decl_handle <= end && decl_handle > last_decl,
            "phone returned invalid or non-advancing ATT Characteristic handle 0x{decl_handle:04x}"
        );
        let props = chunk[2];
        let val_handle = u16::from_le_bytes([chunk[3], chunk[4]]);
        let uuid = if entry_len == 7 {
            GattUuid::Uuid16(u16::from_le_bytes([chunk[5], chunk[6]]))
        } else {
            GattUuid::Uuid128(chunk[5..21].try_into().unwrap())
        };
        last_decl = decl_handle;
        batch.push((decl_handle, props, val_handle, uuid));
    }
    ensure!(!batch.is_empty(), "empty ATT Characteristic response");
    if last_decl >= end || last_decl == 0xFFFF {
        return Ok((batch, None));
    }
    let next = last_decl + 1;
    if next <= start {
        bail!("ATT Characteristic handles did not advance (start=0x{start:04x}, last=0x{last_decl:04x})");
    }
    Ok((batch, Some(next)))
}

fn parse_find_info_rsp(rsp: &[u8], start: u16, end: u16) -> Result<(Option<u16>, Option<u16>)> {
    ensure!(rsp.len() >= 2, "truncated ATT Find Info response");
    let format = rsp[1];
    let entry_len = match format {
        1 => 4,
        2 => 18,
        other => bail!("unsupported ATT Find Info format {other}"),
    };
    let mut count = 0usize;
    let mut last_handle = 0u16;
    for chunk in rsp[2..].chunks_exact(entry_len) {
        let handle = u16::from_le_bytes([chunk[0], chunk[1]]);
        ensure!(
            handle >= start && handle <= end && handle > last_handle,
            "phone returned invalid or non-advancing ATT Descriptor handle 0x{handle:04x}"
        );
        last_handle = handle;
        count += 1;
        if format == 1 && u16::from_le_bytes([chunk[2], chunk[3]]) == UUID_CCCD {
            return Ok((Some(handle), None));
        }
    }
    ensure!(count > 0, "empty ATT Find Info response");
    if last_handle >= end || last_handle == 0xFFFF {
        return Ok((None, None));
    }
    let next = last_handle + 1;
    if next <= start {
        bail!("ATT Find Info handles did not advance (start=0x{start:04x}, last=0x{last_handle:04x})");
    }
    Ok((None, Some(next)))
}

#[cfg(test)]
mod tests {
    use super::{
        ATT_FIND_INFO_RSP, ATT_READ_BY_GROUP_TYPE_RSP, ATT_READ_BY_TYPE_RSP,
        parse_characteristics_rsp, parse_find_info_rsp, parse_primary_services_rsp,
    };

    #[test]
    fn rejects_non_advancing_and_inverted_att_handles() {
        // Primary service with inverted range (end < start)
        let inverted = [
            ATT_READ_BY_GROUP_TYPE_RSP,
            6,
            0x10,
            0x00,
            0x05,
            0x00,
            0x00,
            0x18,
        ];
        assert!(parse_primary_services_rsp(&inverted, 0x0010).is_err());

        // Primary service going backwards below start
        let backwards = [
            ATT_READ_BY_GROUP_TYPE_RSP,
            6,
            0x01,
            0x00,
            0x02,
            0x00,
            0x00,
            0x18,
        ];
        assert!(parse_primary_services_rsp(&backwards, 0x0010).is_err());

        // Empty primary service response
        let empty = [ATT_READ_BY_GROUP_TYPE_RSP, 6];
        assert!(parse_primary_services_rsp(&empty, 0x0001).is_err());

        // Characteristic handle below start (would spin)
        let bad_char = [
            ATT_READ_BY_TYPE_RSP,
            7,
            0x05,
            0x00,
            0x08,
            0x06,
            0x00,
            0x00,
            0x2a,
        ];
        assert!(parse_characteristics_rsp(&bad_char, 0x0010, 0x0020).is_err());

        // Find Info handle below start (would spin)
        let bad_desc = [ATT_FIND_INFO_RSP, 1, 0x05, 0x00, 0x01, 0x29];
        assert!(parse_find_info_rsp(&bad_desc, 0x0010, 0x0020).is_err());

        // Valid advancing response advances start cleanly
        let good_svc = [
            ATT_READ_BY_GROUP_TYPE_RSP,
            6,
            0x10,
            0x00,
            0x15,
            0x00,
            0xc0,
            0xfc,
        ];
        let (svcs, next) = parse_primary_services_rsp(&good_svc, 0x0010).unwrap();
        assert_eq!(svcs.len(), 1);
        assert_eq!(next, Some(0x0016));
    }
}
