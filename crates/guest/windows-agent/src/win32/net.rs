//! The native network over IP Helper: the node's NIC chosen from the interface table, the DHCP
//! client checked disabled, the earlier addresses and default routes removed, then the MTU, each
//! family's address, the gateway as a permanent neighbour, the default route and the resolver
//! installed.

use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ptr::{null, null_mut};

use agentrun_guest_wire::AgentError;
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NOT_FOUND, ERROR_OBJECT_ALREADY_EXISTS, NO_ERROR, WIN32_ERROR,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    ConvertInterfaceLuidToGuid, CreateIpForwardEntry2, CreateIpNetEntry2,
    CreateUnicastIpAddressEntry, DNS_INTERFACE_SETTINGS, DNS_INTERFACE_SETTINGS_VERSION1,
    DNS_SETTING_IPV6, DNS_SETTING_NAMESERVER, DeleteIpForwardEntry2, DeleteUnicastIpAddressEntry,
    FreeMibTable, GetIfTable2, GetIpForwardTable2, GetIpInterfaceEntry, GetUnicastIpAddressTable,
    IF_TYPE_ETHERNET_CSMACD, InitializeIpForwardEntry, InitializeIpInterfaceEntry,
    InitializeUnicastIpAddressEntry, MIB_IF_ROW2, MIB_IF_TABLE2, MIB_IPFORWARD_ROW2,
    MIB_IPFORWARD_TABLE2, MIB_IPINTERFACE_ROW, MIB_IPNET_ROW2, MIB_UNICASTIPADDRESS_ROW,
    MIB_UNICASTIPADDRESS_TABLE, SetInterfaceDnsSettings, SetIpForwardEntry2, SetIpInterfaceEntry,
    SetIpNetEntry2, SetUnicastIpAddressEntry,
};
use windows_sys::Win32::NetworkManagement::Ndis::{IfOperStatusNotPresent, NET_LUID_LH};
use windows_sys::Win32::Networking::WinSock::{
    ADDRESS_FAMILY, AF_INET, AF_INET6, AF_UNSPEC, IN_ADDR, IN_ADDR_0, IN6_ADDR, IN6_ADDR_0,
    IpDadStatePreferred, MIB_IPPROTO_NETMGMT, NlnsPermanent, RouterDiscoveryDisabled, SOCKADDR_IN,
    SOCKADDR_IN6, SOCKADDR_IN6_0, SOCKADDR_INET,
};
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW,
    QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_DISABLED, SERVICE_QUERY_CONFIG,
    SERVICE_QUERY_STATUS, SERVICE_STATUS, SERVICE_STOPPED,
};
use windows_sys::core::GUID;

use crate::command_line::wide;
use crate::network::{
    Adapter, DhcpClient, IpFamily, NetworkPlan, check_dhcp_client, choose_adapter, resolvers,
};
use crate::refusal::internal;

/// The interface table's flags: a hardware interface, a filter interface.
const HARDWARE_INTERFACE: u8 = 0b01;
const FILTER_INTERFACE: u8 = 0b10;

fn failed(step: &str, status: WIN32_ERROR) -> AgentError {
    internal(format!(
        "cannot {step}: {}",
        std::io::Error::from_raw_os_error(status as i32)
    ))
}

/// A table IP Helper allocated, freed once.
struct MibTable(*const c_void);

impl Drop for MibTable {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the table came from an IP Helper call that allocates for FreeMibTable,
            // and is freed once.
            unsafe { FreeMibTable(self.0) };
        }
    }
}

/// Every interface, as the network's choice reads it.
#[allow(unsafe_code)]
fn adapters() -> Result<Vec<Adapter>, AgentError> {
    let mut table: *mut MIB_IF_TABLE2 = null_mut();
    // SAFETY: the out pointer is a valid local; the table is freed by its guard.
    let status = unsafe { GetIfTable2(&mut table) };
    if status != NO_ERROR {
        return Err(failed("list the interfaces", status));
    }
    let _guard = MibTable(table.cast_const().cast());
    // SAFETY: GetIfTable2 succeeded: the table holds NumEntries rows from its first.
    let rows: &[MIB_IF_ROW2] = unsafe {
        std::slice::from_raw_parts(
            (&raw const (*table).Table).cast::<MIB_IF_ROW2>(),
            (*table).NumEntries as usize,
        )
    };
    Ok(rows
        .iter()
        .map(|row| {
            let bits = row.InterfaceAndOperStatusFlags._bitfield;
            let length = (row.PhysicalAddressLength as usize).min(row.PhysicalAddress.len());
            Adapter {
                index: row.InterfaceIndex,
                // SAFETY: `Value` covers every bit of the LUID.
                luid: unsafe { row.InterfaceLuid.Value },
                mac: row.PhysicalAddress[..length].to_vec(),
                ethernet: row.Type == IF_TYPE_ETHERNET_CSMACD,
                filter: bits & FILTER_INTERFACE != 0,
                present: bits & HARDWARE_INTERFACE != 0 && row.OperStatus != IfOperStatusNotPresent,
            }
        })
        .collect())
}

fn luid(value: u64) -> NET_LUID_LH {
    NET_LUID_LH { Value: value }
}

fn sockaddr(address: IpAddr) -> SOCKADDR_INET {
    let mut out = SOCKADDR_INET::default();
    match address {
        IpAddr::V4(v4) => {
            out.Ipv4 = SOCKADDR_IN {
                sin_family: AF_INET,
                sin_port: 0,
                sin_addr: IN_ADDR {
                    S_un: IN_ADDR_0 {
                        S_addr: u32::from_ne_bytes(v4.octets()),
                    },
                },
                sin_zero: [0; 8],
            };
        }
        IpAddr::V6(v6) => {
            out.Ipv6 = SOCKADDR_IN6 {
                sin6_family: AF_INET6,
                sin6_port: 0,
                sin6_flowinfo: 0,
                sin6_addr: IN6_ADDR {
                    u: IN6_ADDR_0 { Byte: v6.octets() },
                },
                Anonymous: SOCKADDR_IN6_0 { sin6_scope_id: 0 },
            };
        }
    }
    out
}

/// Whether an address row is an IPv6 link-local address, which stays.
#[allow(unsafe_code)]
fn link_local(address: &SOCKADDR_INET) -> bool {
    // SAFETY: the family member overlays the first field of every member.
    let family = unsafe { address.si_family };
    if family != AF_INET6 {
        return false;
    }
    // SAFETY: the family says the IPv6 member is the one written.
    let bytes = unsafe { address.Ipv6.sin6_addr.u.Byte };
    Ipv6Addr::from(bytes).is_unicast_link_local()
}

/// Removes the NIC's earlier addresses, IPv6 link-local ones aside.
#[allow(unsafe_code)]
fn remove_addresses(nic: u64) -> Result<(), AgentError> {
    let mut table: *mut MIB_UNICASTIPADDRESS_TABLE = null_mut();
    // SAFETY: the out pointer is a valid local; the table is freed by its guard.
    let status = unsafe { GetUnicastIpAddressTable(AF_UNSPEC, &mut table) };
    if status != NO_ERROR {
        return Err(failed("list the addresses", status));
    }
    let _guard = MibTable(table.cast_const().cast());
    // SAFETY: the call succeeded: the table holds NumEntries rows from its first.
    let rows: &[MIB_UNICASTIPADDRESS_ROW] = unsafe {
        std::slice::from_raw_parts(
            (&raw const (*table).Table).cast::<MIB_UNICASTIPADDRESS_ROW>(),
            (*table).NumEntries as usize,
        )
    };
    for row in rows {
        // SAFETY: `Value` covers every bit of the LUID.
        let owner = unsafe { row.InterfaceLuid.Value };
        if owner != nic || link_local(&row.Address) {
            continue;
        }
        // SAFETY: the row is one the table holds, passed back as it was read.
        let status = unsafe { DeleteUnicastIpAddressEntry(row) };
        if status != NO_ERROR && status != ERROR_NOT_FOUND {
            return Err(failed("remove an earlier address", status));
        }
    }
    Ok(())
}

/// Removes the NIC's earlier default routes.
#[allow(unsafe_code)]
fn remove_default_routes(nic: u64) -> Result<(), AgentError> {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = null_mut();
    // SAFETY: the out pointer is a valid local; the table is freed by its guard.
    let status = unsafe { GetIpForwardTable2(AF_UNSPEC, &mut table) };
    if status != NO_ERROR {
        return Err(failed("list the routes", status));
    }
    let _guard = MibTable(table.cast_const().cast());
    // SAFETY: the call succeeded: the table holds NumEntries rows from its first.
    let rows: &[MIB_IPFORWARD_ROW2] = unsafe {
        std::slice::from_raw_parts(
            (&raw const (*table).Table).cast::<MIB_IPFORWARD_ROW2>(),
            (*table).NumEntries as usize,
        )
    };
    for row in rows {
        // SAFETY: `Value` covers every bit of the LUID.
        let owner = unsafe { row.InterfaceLuid.Value };
        if owner != nic || row.DestinationPrefix.PrefixLength != 0 {
            continue;
        }
        // SAFETY: the row is one the table holds, passed back as it was read.
        let status = unsafe { DeleteIpForwardEntry2(row) };
        if status != NO_ERROR && status != ERROR_NOT_FOUND {
            return Err(failed("remove an earlier default route", status));
        }
    }
    Ok(())
}

/// Sets one family of the interface: its MTU, no router discovery, no DHCP that a router's
/// message would start, and no duplicate detection, which leaves an address unusable for some
/// seconds.
#[allow(unsafe_code)]
fn set_interface(nic: u64, family: ADDRESS_FAMILY, mtu: u32) -> Result<(), AgentError> {
    let mut row = MIB_IPINTERFACE_ROW::default();
    // SAFETY: `row` is a valid row to initialize.
    unsafe { InitializeIpInterfaceEntry(&mut row) };
    row.Family = family;
    row.InterfaceLuid = luid(nic);
    // SAFETY: the row names its family and interface.
    let status = unsafe { GetIpInterfaceEntry(&mut row) };
    if status != NO_ERROR {
        return Err(failed("read the interface", status));
    }
    row.NlMtu = mtu;
    row.SitePrefixLength = 0;
    row.RouterDiscoveryBehavior = RouterDiscoveryDisabled;
    row.ManagedAddressConfigurationSupported = false;
    row.OtherStatefulConfigurationSupported = false;
    row.DadTransmits = 0;
    // SAFETY: the row was read back and changed in place.
    let status = unsafe { SetIpInterfaceEntry(&mut row) };
    if status != NO_ERROR {
        return Err(failed("set the interface", status));
    }
    Ok(())
}

#[allow(unsafe_code)]
fn add_address(nic: u64, address: IpAddr, prefix_len: u8) -> Result<(), AgentError> {
    let mut row = MIB_UNICASTIPADDRESS_ROW::default();
    // SAFETY: `row` is a valid row to initialize.
    unsafe { InitializeUnicastIpAddressEntry(&mut row) };
    row.InterfaceLuid = luid(nic);
    row.Address = sockaddr(address);
    row.OnLinkPrefixLength = prefix_len;
    row.DadState = IpDadStatePreferred;
    // SAFETY: the row is initialized and filled.
    let mut status = unsafe { CreateUnicastIpAddressEntry(&row) };
    if status == ERROR_OBJECT_ALREADY_EXISTS {
        // SAFETY: as above.
        status = unsafe { SetUnicastIpAddressEntry(&row) };
    }
    if status != NO_ERROR {
        return Err(failed("add the address", status));
    }
    Ok(())
}

#[allow(unsafe_code)]
fn add_neighbour(nic: u64, gateway: IpAddr, mac: [u8; 6]) -> Result<(), AgentError> {
    let mut physical = [0u8; 32];
    physical[..6].copy_from_slice(&mac);
    let row = MIB_IPNET_ROW2 {
        Address: sockaddr(gateway),
        InterfaceLuid: luid(nic),
        PhysicalAddress: physical,
        PhysicalAddressLength: 6,
        State: NlnsPermanent,
        ..MIB_IPNET_ROW2::default()
    };
    // SAFETY: the row is filled.
    let mut status = unsafe { CreateIpNetEntry2(&row) };
    if status == ERROR_OBJECT_ALREADY_EXISTS {
        // SAFETY: as above.
        status = unsafe { SetIpNetEntry2(&row) };
    }
    if status != NO_ERROR {
        return Err(failed("hold the gateway as a neighbour", status));
    }
    Ok(())
}

#[allow(unsafe_code)]
fn add_default_route(nic: u64, gateway: IpAddr) -> Result<(), AgentError> {
    let mut row = MIB_IPFORWARD_ROW2::default();
    // SAFETY: `row` is a valid row to initialize.
    unsafe { InitializeIpForwardEntry(&mut row) };
    row.InterfaceLuid = luid(nic);
    let unspecified = match gateway {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    row.DestinationPrefix.Prefix = sockaddr(unspecified);
    row.DestinationPrefix.PrefixLength = 0;
    row.NextHop = sockaddr(gateway);
    row.Protocol = MIB_IPPROTO_NETMGMT;
    row.Metric = 0;
    // SAFETY: the row is initialized and filled.
    let mut status = unsafe { CreateIpForwardEntry2(&row) };
    if status == ERROR_OBJECT_ALREADY_EXISTS {
        // SAFETY: as above.
        status = unsafe { SetIpForwardEntry2(&row) };
    }
    if status != NO_ERROR {
        return Err(failed("add the default route", status));
    }
    Ok(())
}

/// Sets the resolver of one family of the interface; an empty `server` takes it away.
#[allow(unsafe_code)]
fn set_resolver(nic: u64, family: IpFamily, server: &str) -> Result<(), AgentError> {
    let mut guid = GUID::from_u128(0);
    let id = luid(nic);
    // SAFETY: both pointers are valid locals.
    let status = unsafe { ConvertInterfaceLuidToGuid(&id, &mut guid) };
    if status != NO_ERROR {
        return Err(failed("name the interface", status));
    }
    let clears = server.is_empty();
    let mut server = wide(server);
    let family = match family {
        IpFamily::V4 => 0,
        IpFamily::V6 => DNS_SETTING_IPV6,
    };
    let settings = DNS_INTERFACE_SETTINGS {
        Version: DNS_INTERFACE_SETTINGS_VERSION1,
        Flags: u64::from(DNS_SETTING_NAMESERVER | family),
        NameServer: server.as_mut_ptr(),
        ..DNS_INTERFACE_SETTINGS::default()
    };
    // SAFETY: the settings and the server text they point to outlive the call.
    let status = unsafe { SetInterfaceDnsSettings(guid, &settings) };
    // An interface without the family has no resolver of it to take away.
    let absent = clears && matches!(status, ERROR_FILE_NOT_FOUND | ERROR_NOT_FOUND);
    if status != NO_ERROR && !absent {
        return Err(failed("set the resolver", status));
    }
    Ok(())
}

/// A service manager handle, closed once.
struct ScHandle(SC_HANDLE);

impl Drop for ScHandle {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the handle came from the manager and is closed once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

/// The DHCP client's service. One that is missing is an error: nothing says then what else keeps
/// the addresses.
#[allow(unsafe_code)]
fn dhcp_client() -> Result<DhcpClient, AgentError> {
    let failed = |what: &str| {
        internal(format!(
            "cannot {what}: {}",
            std::io::Error::last_os_error()
        ))
    };
    // SAFETY: the local manager's active database; null names are the defaults.
    let manager = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
    if manager.is_null() {
        return Err(failed("open the service manager"));
    }
    let manager = ScHandle(manager);
    let name = wide("Dhcp");
    let access = SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG;
    // SAFETY: the manager is open and the name NUL-ended; a missing service answers null.
    let service = unsafe { OpenServiceW(manager.0, name.as_ptr(), access) };
    if service.is_null() {
        return Err(failed("open the DHCP client's service"));
    }
    let service = ScHandle(service);
    let mut status = SERVICE_STATUS::default();
    // SAFETY: the service is open and `status` a valid out pointer.
    if unsafe { QueryServiceStatus(service.0, &mut status) } == 0 {
        return Err(failed("read the DHCP client's state"));
    }
    // The configuration is at most 8 KiB, its texts included.
    let mut buffer = vec![0u64; 1024];
    let mut needed = 0u32;
    // SAFETY: the service is open; the buffer holds the size it is said to, aligned for the
    // structure at its start.
    let read = unsafe {
        QueryServiceConfigW(
            service.0,
            buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>(),
            (buffer.len() * size_of::<u64>()) as u32,
            &mut needed,
        )
    };
    if read == 0 {
        return Err(failed("read the DHCP client's configuration"));
    }
    // SAFETY: the call succeeded, so the buffer starts with the structure.
    let start = unsafe { (*buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>()).dwStartType };
    Ok(DhcpClient {
        disabled: start == SERVICE_DISABLED,
        stopped: status.dwCurrentState == SERVICE_STOPPED,
    })
}

/// Applies a native network to the guest's one NIC.
pub fn apply(plan: &NetworkPlan) -> Result<(), AgentError> {
    let adapters = adapters()?;
    let nic = choose_adapter(&adapters)?;
    check_dhcp_client(dhcp_client()?)?;
    let id = nic.luid;
    remove_addresses(id)?;
    remove_default_routes(id)?;
    if let Some(v4) = &plan.ipv4 {
        set_interface(id, AF_INET, plan.mtu)?;
        add_address(id, IpAddr::V4(v4.address), v4.prefix_len)?;
        add_neighbour(id, IpAddr::V4(v4.gateway), plan.gateway_mac)?;
        add_default_route(id, IpAddr::V4(v4.gateway))?;
    }
    if let Some(v6) = &plan.ipv6 {
        set_interface(id, AF_INET6, plan.mtu)?;
        add_address(id, IpAddr::V6(v6.address), v6.prefix_len)?;
        add_neighbour(id, IpAddr::V6(v6.gateway), plan.gateway_mac)?;
        add_default_route(id, IpAddr::V6(v6.gateway))?;
    }
    for (family, server) in resolvers(plan) {
        set_resolver(id, family, &server)?;
    }
    Ok(())
}
