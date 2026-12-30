//! The kill switch of the whole-device tunnel: Windows' own packet filter (WFP) lets connections out
//! only through the tunnel.
//!
//! The tunnel's helper sets it ([`super::tunnel`]), as only an administrator may. The filters belong
//! to a dynamic session: Windows removes them when the helper ends, however it ends, so that at the
//! latest a restart of the computer brings the connection back.
//!
//! Still allowed beside the tunnel: this computer itself, the home network (but not its DNS, which
//! would ask the internet), DHCP, the engine, and Prism Relay's program, whose connections follow its
//! own settings.

use crate::v2ray::{PRIVATE, TUNNEL_ADDRESS};
use anyhow::{Context, Result, ensure};
use std::ffi::c_void;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::WindowsFilteringPlatform::*;
use windows_sys::Win32::System::Rpc::RPC_C_AUTHN_WINNT;
use windows_sys::core::GUID;

/// [`PRIVATE`] for IPv6: unique local, link-local and multicast addresses.
const PRIVATE_V6: &[(Ipv6Addr, u8)] = &[
    (Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0), 7),
    (Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), 10),
    (Ipv6Addr::new(0xff00, 0, 0, 0, 0, 0, 0, 0), 8),
];

const UDP: u8 = 17;

// Of the filters that fit a connection, the heaviest decides.
const EVERYTHING: u8 = 0;
const HOME: u8 = 1;
const DNS: u8 = 2;
const ALWAYS: u8 = 3;

/// The filters. Dropping this removes them.
pub(super) struct Block(usize);

impl Block {
    /// `programs` may connect beside the tunnel.
    pub fn new(programs: &[&Path]) -> Result<Block> {
        let name = wide("Prism Relay kill switch");
        // SAFETY: plain Win32 calls. All zeroes is a valid value of these structures, and what
        // they point to outlives the calls.
        unsafe {
            let mut session: FWPM_SESSION0 = std::mem::zeroed();
            session.displayData.name = name.as_ptr().cast_mut();
            session.flags = FWPM_SESSION_FLAG_DYNAMIC;
            let mut engine: HANDLE = null_mut();
            check(
                FwpmEngineOpen0(null(), RPC_C_AUTHN_WINNT, null(), &session, &mut engine),
                "opening the filter engine",
            )?;
            // From here on, dropping it closes the session.
            let block = Block(engine as usize);
            check(FwpmTransactionBegin0(engine, 0), "beginning")?;
            let layer = GUID::from_u128(uuid::Uuid::new_v4().as_u128());
            let mut sub: FWPM_SUBLAYER0 = std::mem::zeroed();
            sub.subLayerKey = layer;
            sub.displayData.name = name.as_ptr().cast_mut();
            sub.weight = u16::MAX;
            check(FwpmSubLayerAdd0(engine, &sub, null_mut()), "adding a layer")?;
            Filters {
                engine,
                layer,
                name: &name,
            }
            .add_all(programs)?;
            check(FwpmTransactionCommit0(engine), "committing")?;
            Ok(block)
        }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: the handle came from `FwpmEngineOpen0` and is closed once.
        unsafe {
            FwpmEngineClose0(self.0 as HANDLE);
        }
    }
}

struct Filters<'a> {
    engine: HANDLE,
    layer: GUID,
    name: &'a [u16],
}

impl Filters<'_> {
    unsafe fn add_all(&self, programs: &[&Path]) -> Result<()> {
        const V4: GUID = FWPM_LAYER_ALE_AUTH_CONNECT_V4;
        const V6: GUID = FWPM_LAYER_ALE_AUTH_CONNECT_V6;
        const YES: u32 = FWP_ACTION_PERMIT;
        const NO: u32 = FWP_ACTION_BLOCK;
        // SAFETY: as in `Block::new`; the masks and names outlive the calls that read them.
        unsafe {
            for at in [V4, V6] {
                self.add(at, EVERYTHING, NO, &mut [])?;
                let port = when(FWPM_CONDITION_IP_REMOTE_PORT, uint16(53));
                self.add(at, DNS, NO, &mut [port])?;
                let mut loopback =
                    when(FWPM_CONDITION_FLAGS, uint32(FWP_CONDITION_FLAG_IS_LOOPBACK));
                loopback.matchType = FWP_MATCH_FLAGS_ALL_SET;
                self.add(at, ALWAYS, YES, &mut [loopback])?;
            }
            for program in programs {
                let path = wide(program);
                let mut id: *mut FWP_BYTE_BLOB = null_mut();
                check(
                    FwpmGetAppIdFromFileName0(path.as_ptr(), &mut id),
                    "naming a program",
                )?;
                let mut value: FWP_CONDITION_VALUE0 = std::mem::zeroed();
                value.r#type = FWP_BYTE_BLOB_TYPE;
                value.Anonymous.byteBlob = id;
                let mut is = [when(FWPM_CONDITION_ALE_APP_ID, value)];
                let added = self
                    .add(V4, ALWAYS, YES, &mut is)
                    .and_then(|()| self.add(V6, ALWAYS, YES, &mut is));
                let mut id: *mut c_void = id.cast();
                FwpmFreeMemory0(&mut id);
                added?;
            }
            // Into the tunnel: only its adapter has this address, and only while it is there.
            let tunnel = uint32(u32::from(TUNNEL_ADDRESS));
            let from = when(FWPM_CONDITION_IP_LOCAL_ADDRESS, tunnel);
            self.add(V4, ALWAYS, YES, &mut [from])?;
            let mut udp: FWP_CONDITION_VALUE0 = std::mem::zeroed();
            udp.r#type = FWP_UINT8;
            udp.Anonymous.uint8 = UDP;
            let mut dhcp = [
                when(FWPM_CONDITION_IP_PROTOCOL, udp),
                when(FWPM_CONDITION_IP_REMOTE_PORT, uint16(67)),
            ];
            self.add(V4, ALWAYS, YES, &mut dhcp)?;

            // Conditions on the same field: one of them is enough.
            let mut home = home_v4()?;
            let mut near: Vec<_> = home
                .iter_mut()
                .map(|net| {
                    let mut value: FWP_CONDITION_VALUE0 = std::mem::zeroed();
                    value.r#type = FWP_V4_ADDR_MASK;
                    value.Anonymous.v4AddrMask = net;
                    when(FWPM_CONDITION_IP_REMOTE_ADDRESS, value)
                })
                .collect();
            self.add(V4, HOME, YES, &mut near)?;
            let mut home: Vec<_> = PRIVATE_V6
                .iter()
                .map(|(ip, bits)| FWP_V6_ADDR_AND_MASK {
                    addr: ip.octets(),
                    prefixLength: *bits,
                })
                .collect();
            let mut near: Vec<_> = home
                .iter_mut()
                .map(|net| {
                    let mut value: FWP_CONDITION_VALUE0 = std::mem::zeroed();
                    value.r#type = FWP_V6_ADDR_MASK;
                    value.Anonymous.v6AddrMask = net;
                    when(FWPM_CONDITION_IP_REMOTE_ADDRESS, value)
                })
                .collect();
            self.add(V6, HOME, YES, &mut near)
        }
    }

    unsafe fn add(
        &self,
        at: GUID,
        weight: u8,
        action: u32,
        conditions: &mut [FWPM_FILTER_CONDITION0],
    ) -> Result<()> {
        // SAFETY: as in `Block::new`.
        unsafe {
            let mut filter: FWPM_FILTER0 = std::mem::zeroed();
            filter.displayData.name = self.name.as_ptr().cast_mut();
            filter.layerKey = at;
            filter.subLayerKey = self.layer;
            filter.weight.r#type = FWP_UINT8;
            filter.weight.Anonymous.uint8 = weight;
            filter.numFilterConditions = conditions.len() as u32;
            if !conditions.is_empty() {
                filter.filterCondition = conditions.as_mut_ptr();
            }
            filter.action.r#type = action;
            check(
                FwpmFilterAdd0(self.engine, &filter, null_mut(), null_mut()),
                "adding a filter",
            )
        }
    }
}

/// [`PRIVATE`] as addresses and masks.
fn home_v4() -> Result<Vec<FWP_V4_ADDR_AND_MASK>> {
    PRIVATE
        .iter()
        .map(|net| {
            let (ip, bits) = net.split_once('/').context("not a network")?;
            let bits: u32 = bits.parse()?;
            Ok(FWP_V4_ADDR_AND_MASK {
                addr: u32::from(ip.parse::<Ipv4Addr>()?),
                mask: u32::MAX.checked_shl(32 - bits).unwrap_or(0),
            })
        })
        .collect()
}

fn when(field: GUID, value: FWP_CONDITION_VALUE0) -> FWPM_FILTER_CONDITION0 {
    FWPM_FILTER_CONDITION0 {
        fieldKey: field,
        matchType: FWP_MATCH_EQUAL,
        conditionValue: value,
    }
}

fn uint16(v: u16) -> FWP_CONDITION_VALUE0 {
    FWP_CONDITION_VALUE0 {
        r#type: FWP_UINT16,
        Anonymous: FWP_CONDITION_VALUE0_0 { uint16: v },
    }
}

fn uint32(v: u32) -> FWP_CONDITION_VALUE0 {
    FWP_CONDITION_VALUE0 {
        r#type: FWP_UINT32,
        Anonymous: FWP_CONDITION_VALUE0_0 { uint32: v },
    }
}

fn check(code: u32, what: &str) -> Result<()> {
    ensure!(
        code == 0,
        "{what}: {}",
        std::io::Error::from_raw_os_error(code as i32)
    );
    Ok(())
}

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_networks_as_masks() {
        let nets = home_v4().unwrap();
        assert_eq!(nets.len(), PRIVATE.len());
        assert_eq!((nets[0].addr, nets[0].mask), (0x0a00_0000, 0xff00_0000));
        let last = nets.last().unwrap();
        assert_eq!((last.addr, last.mask), (u32::MAX, u32::MAX));
    }
}
