//! Byte transports, account authentication and near-field link setup.
pub(crate) mod auth;
pub(crate) mod ble;
pub mod discovery;
pub(crate) mod kcp;
pub(crate) mod lan;
pub(crate) mod link;
pub mod nl80211;
pub(crate) mod upgrade;
