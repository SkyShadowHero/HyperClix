//! BlueZ BLE scan and direct L2CAP ATT byte channel.
pub(crate) mod frame;
pub(crate) mod gatt;
pub(crate) mod link;
pub(crate) mod scan;

pub use gatt::{BleChannel, BleSender};
pub use link::BleLink;
pub use scan::{Advertisement, BleDevice, NearbyOptions, NearbyScanner};
