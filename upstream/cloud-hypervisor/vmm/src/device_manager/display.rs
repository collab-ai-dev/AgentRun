// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A bochs-display compatible framebuffer device.
//!
//! PCI `1234:1111` revision 2, class `0x0380`, subsystem `1af4:1100`. BAR 0
//! is the framebuffer (32-bit, prefetchable, `size` bytes, size-aligned) and
//! BAR 2 the registers (32-bit, 4 KiB); both come from the segment's 32-bit
//! window. The DISPI registers sit at BAR 2 offset 0x500: sixteen registers
//! of 16 bits, read and written with aligned 2-byte accesses. Index 0 reads
//! `0xB0C5`, the interface's ID, and index `0xA` the framebuffer's size in
//! 64 KiB units; every other index keeps what the guest writes. Every other
//! offset of BAR 2 reads 0, so a driver finds neither an EDID blob nor QEMU's
//! extended registers there.
//!
//! The framebuffer is a file shared with the host: mapped shared and given
//! to the hypervisor as a memory slot at BAR 0's address, so a guest's write
//! to it costs no exit and the host reads the pixels from the file. A guest
//! that moves BAR 0 moves the slot. A snapshot holds the registers and the
//! PCI configuration, never the pixels: a restore maps the file that the
//! restored configuration names.

use std::any::Any;
use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier, Mutex};

use hypervisor::MemoryVisibility;
use log::{info, warn};
use pci::{
    BarReprogrammingParams, PCI_CONFIGURATION_ID, PciBarConfiguration, PciBarPrefetchable,
    PciBarRegionType, PciBdf, PciClassCode, PciConfiguration, PciDevice, PciDeviceError,
    PciHeaderType, PciSubclass,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use vm_allocator::{AddressAllocator, SystemAllocator};
use vm_device::{BusDevice, BusDeviceSync, Resource};
use vm_memory::GuestAddress;
use vm_memory::bitmap::AtomicBitmap;
use vm_migration::{
    Migratable, MigratableError, Pausable, Snapshot, Snapshottable, Transportable, snapshot_from_id,
};

use super::{DeviceManager, DeviceManagerError, DeviceManagerResult};
use crate::config::display::size_valid;
use crate::device_node;
use crate::device_tree::DeviceNode;
use crate::memory_manager::{Error as MemoryManagerError, MemoryManager};
use crate::vm_config::VmConfig;

type MmapRegion = vm_memory::MmapRegion<AtomicBitmap>;

const VENDOR_ID: u16 = 0x1234;
const DEVICE_ID: u16 = 0x1111;
const REVISION: u8 = 2;
const SUBSYSTEM_VENDOR_ID: u16 = 0x1af4;
const SUBSYSTEM_ID: u16 = 0x1100;

const FRAMEBUFFER_BAR: usize = 0;
const REGISTERS_BAR: usize = 2;
const REGISTERS_SIZE: u64 = 0x1000;

const DISPI_OFFSET: u64 = 0x500;
const DISPI_REGISTERS: usize = 16;
const DISPI_INDEX_ID: usize = 0;
const DISPI_ID: u16 = 0xb0c5;
const DISPI_INDEX_VIDEO_MEMORY_64K: usize = 0xa;

/// The name of a display whose configuration names no ID.
const DISPLAY_DEVICE_NAME: &str = "__display";

#[derive(Debug, Error)]
pub enum Error {
    #[error("Cannot open the framebuffer {0:?}")]
    Open(PathBuf, #[source] io::Error),
    #[error("The framebuffer {0:?} is not a regular file of {1} bytes")]
    NotAFramebuffer(PathBuf, u64),
    #[error("Cannot map the framebuffer")]
    Map(#[source] MemoryManagerError),
    #[error("Cannot give the framebuffer to the guest")]
    Slot(#[source] MemoryManagerError),
    #[error("Cannot take the framebuffer from the guest")]
    Unslot(#[source] MemoryManagerError),
    #[error("Cannot restore the display's state")]
    Restore(#[source] MigratableError),
    #[error("The display has no framebuffer BAR")]
    NoFramebufferBar,
}

/// Subclass "other" of the display controller class.
struct OtherDisplay;

impl PciSubclass for OtherDisplay {
    fn get_register_value(&self) -> u8 {
        0x80
    }
}

#[derive(Serialize, Deserialize)]
struct DisplayState {
    registers: [u16; DISPI_REGISTERS],
}

pub(crate) struct Display {
    id: String,
    bdf: PciBdf,
    configuration: PciConfiguration,
    bars: Vec<PciBarConfiguration>,
    size: u64,
    registers: [u16; DISPI_REGISTERS],
    framebuffer: MmapRegion,
    memory_manager: Arc<Mutex<MemoryManager>>,
    /// The hypervisor's memory slot of the framebuffer and the guest
    /// address it maps, while it is mapped.
    slot: Option<(u32, u64)>,
}

/// Maps the framebuffer file at `path`, which must be a regular file of
/// exactly `size` bytes.
fn map_framebuffer(path: &Path, size: u64) -> Result<MmapRegion, Error> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| Error::Open(path.to_path_buf(), e))?;
    let metadata = file
        .metadata()
        .map_err(|e| Error::Open(path.to_path_buf(), e))?;
    let len = usize::try_from(size).ok();
    let Some(len) =
        len.filter(|_| metadata.is_file() && metadata.len() == size && size_valid(size))
    else {
        return Err(Error::NotAFramebuffer(path.to_path_buf(), size));
    };
    MemoryManager::create_ram_region_raw(
        &None,
        0,
        len,
        false,
        true,
        false,
        None,
        None,
        Some(file),
        false,
    )
    .map_err(Error::Map)
}

/// The DISPI register that an access of `len` bytes at BAR 2 `offset` names.
fn dispi_index(offset: u64, len: usize) -> Option<usize> {
    let offset = offset.checked_sub(DISPI_OFFSET)?;
    if len != 2 || !offset.is_multiple_of(2) {
        return None;
    }
    usize::try_from(offset / 2)
        .ok()
        .filter(|index| *index < DISPI_REGISTERS)
}

impl Display {
    fn new(
        id: String,
        bdf: PciBdf,
        size: u64,
        framebuffer: MmapRegion,
        memory_manager: Arc<Mutex<MemoryManager>>,
        snapshot: Option<&Snapshot>,
    ) -> Result<Self, Error> {
        let configuration_state =
            vm_migration::state_from_id(snapshot, PCI_CONFIGURATION_ID).map_err(Error::Restore)?;
        let state: Option<DisplayState> = snapshot
            .map(Snapshot::to_state)
            .transpose()
            .map_err(Error::Restore)?;
        let configuration = PciConfiguration::new(
            VENDOR_ID,
            DEVICE_ID,
            REVISION,
            PciClassCode::DisplayController,
            &OtherDisplay,
            None,
            PciHeaderType::Device,
            SUBSYSTEM_VENDOR_ID,
            SUBSYSTEM_ID,
            None,
            configuration_state,
        );
        Ok(Display {
            id,
            bdf,
            configuration,
            bars: Vec::new(),
            size,
            registers: state.map_or([0; DISPI_REGISTERS], |state| state.registers),
            framebuffer,
            memory_manager,
            slot: None,
        })
    }

    /// Gives the framebuffer to the guest at `base`.
    fn map(&mut self, base: u64) -> Result<(), Error> {
        let mut memory_manager = self.memory_manager.lock().unwrap();
        // SAFETY: the framebuffer's mapping is valid and lives as long as the
        // device, which the guest's memory map holds until the VM is gone.
        let slot = unsafe {
            memory_manager.create_userspace_mapping(
                base,
                self.framebuffer.size(),
                self.framebuffer.as_ptr(),
                false,
                false,
                false,
                MemoryVisibility::Shared,
            )
        }
        .map_err(Error::Slot)?;
        self.slot = Some((slot, base));
        Ok(())
    }

    /// Takes the framebuffer from the guest.
    fn unmap(&mut self) -> Result<(), Error> {
        let Some((slot, base)) = self.slot.take() else {
            return Ok(());
        };
        let mut memory_manager = self.memory_manager.lock().unwrap();
        // SAFETY: the slot was made from this mapping by `map`.
        unsafe {
            memory_manager.remove_userspace_mapping(
                base,
                self.framebuffer.size(),
                self.framebuffer.as_ptr(),
                false,
                slot,
            )
        }
        .map_err(Error::Unslot)
    }

    fn register(&self, index: usize) -> u16 {
        match index {
            DISPI_INDEX_ID => DISPI_ID,
            DISPI_INDEX_VIDEO_MEMORY_64K => (self.size >> 16) as u16,
            index => self.registers[index],
        }
    }

    fn is_registers_bar(&self, base: u64) -> bool {
        self.bars
            .iter()
            .any(|bar| bar.idx() == REGISTERS_BAR && bar.addr() == base)
    }
}

impl BusDevice for Display {
    fn read(&mut self, base: u64, offset: u64, data: &mut [u8]) {
        self.read_bar(base, offset, data);
    }

    fn write(&mut self, base: u64, offset: u64, data: &[u8]) -> Option<Arc<Barrier>> {
        self.write_bar(base, offset, data)
    }
}

impl PciDevice for Display {
    fn allocate_bars(
        &mut self,
        _allocator: &mut SystemAllocator,
        mmio32_allocator: &mut AddressAllocator,
        _mmio64_allocator: &mut AddressAllocator,
        resources: Option<Vec<Resource>>,
    ) -> Result<Vec<PciBarConfiguration>, PciDeviceError> {
        let restoring = resources.is_some();
        let (mut framebuffer, mut registers) = (None, None);
        for resource in resources.into_iter().flatten() {
            match resource {
                Resource::PciBar {
                    index: FRAMEBUFFER_BAR,
                    base,
                    ..
                } => framebuffer = Some(GuestAddress(base)),
                Resource::PciBar {
                    index: REGISTERS_BAR,
                    base,
                    ..
                } => registers = Some(GuestAddress(base)),
                resource => return Err(PciDeviceError::InvalidResource(resource)),
            }
        }
        if restoring && (framebuffer.is_none() || registers.is_none()) {
            return Err(PciDeviceError::MissingResource);
        }

        let framebuffer = mmio32_allocator
            .allocate(framebuffer, self.size, Some(self.size))
            .ok_or(PciDeviceError::IoAllocationFailed(self.size))?;
        let Some(registers) =
            mmio32_allocator.allocate(registers, REGISTERS_SIZE, Some(REGISTERS_SIZE))
        else {
            mmio32_allocator.free(framebuffer, self.size);
            return Err(PciDeviceError::IoAllocationFailed(REGISTERS_SIZE));
        };

        let bars = vec![
            PciBarConfiguration::default()
                .set_index(FRAMEBUFFER_BAR)
                .set_address(framebuffer.0)
                .set_size(self.size)
                .set_region_type(PciBarRegionType::Memory32BitRegion)
                .set_prefetchable(PciBarPrefetchable::Prefetchable),
            PciBarConfiguration::default()
                .set_index(REGISTERS_BAR)
                .set_address(registers.0)
                .set_size(REGISTERS_SIZE)
                .set_region_type(PciBarRegionType::Memory32BitRegion)
                .set_prefetchable(PciBarPrefetchable::NotPrefetchable),
        ];
        // A restored configuration space holds its BARs already.
        if !restoring {
            for bar in &bars {
                self.configuration
                    .add_pci_bar(bar)
                    .map_err(|e| PciDeviceError::IoRegistrationFailed(bar.addr(), e))?;
            }
        }
        self.bars.clone_from(&bars);
        Ok(bars)
    }

    fn free_bars(
        &mut self,
        _allocator: &mut SystemAllocator,
        mmio32_allocator: &mut AddressAllocator,
        _mmio64_allocator: &mut AddressAllocator,
    ) -> Result<(), PciDeviceError> {
        for bar in self.bars.drain(..) {
            mmio32_allocator.free(GuestAddress(bar.addr()), bar.size());
        }
        Ok(())
    }

    fn write_config_register(
        &mut self,
        reg_idx: usize,
        offset: u64,
        data: &[u8],
    ) -> (Vec<BarReprogrammingParams>, Option<Arc<Barrier>>) {
        (
            self.configuration
                .write_config_register(reg_idx, offset, data),
            None,
        )
    }

    fn read_config_register(&mut self, reg_idx: usize) -> u32 {
        self.configuration.read_reg(reg_idx)
    }

    fn read_bar(&mut self, base: u64, offset: u64, data: &mut [u8]) {
        data.fill(0);
        if self.is_registers_bar(base)
            && let Some(index) = dispi_index(offset, data.len())
        {
            data.copy_from_slice(&self.register(index).to_le_bytes());
        }
    }

    fn write_bar(&mut self, base: u64, offset: u64, data: &[u8]) -> Option<Arc<Barrier>> {
        if self.is_registers_bar(base)
            && let Some(index) = dispi_index(offset, data.len())
            && index != DISPI_INDEX_ID
            && index != DISPI_INDEX_VIDEO_MEMORY_64K
        {
            self.registers[index] = u16::from_le_bytes([data[0], data[1]]);
        }
        None
    }

    fn move_bar(&mut self, bar_idx: usize, new_base: u64) -> io::Result<()> {
        if bar_idx == FRAMEBUFFER_BAR {
            let old_base = self.slot.map(|(_, base)| base);
            self.unmap().map_err(io::Error::other)?;
            if let Err(e) = self.map(new_base) {
                // Keep the framebuffer where the guest still finds it.
                if let Some(old_base) = old_base
                    && let Err(e) = self.map(old_base)
                {
                    warn!("Cannot give the framebuffer back at {old_base:#x}: {e}");
                }
                return Err(io::Error::other(e));
            }
        }
        for bar in &mut self.bars {
            if bar.idx() == bar_idx {
                *bar = bar.set_address(new_base);
            }
        }
        Ok(())
    }

    fn restore_bar_addr(&mut self, params: &BarReprogrammingParams) {
        self.configuration.restore_bar_addr(params);
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn id(&self) -> Option<String> {
        Some(self.id.clone())
    }

    fn bdf(&self) -> PciBdf {
        self.bdf
    }
}

impl Pausable for Display {}

impl Snapshottable for Display {
    fn id(&self) -> String {
        self.id.clone()
    }

    fn snapshot(&mut self) -> Result<Snapshot, MigratableError> {
        let mut snapshot = Snapshot::new_from_state(&DisplayState {
            registers: self.registers,
        })?;
        snapshot.add_snapshot(self.configuration.id(), self.configuration.snapshot()?);
        Ok(snapshot)
    }
}

impl Transportable for Display {}

impl Migratable for Display {}

impl DeviceManager {
    /// Adds the display that the configuration names, if any.
    pub(super) fn add_display(&mut self, snapshot: Option<&Snapshot>) -> DeviceManagerResult<()> {
        let Some(config) = self.config.lock().unwrap().display.clone() else {
            return Ok(());
        };
        let id = config
            .pci_common
            .id
            .clone()
            .unwrap_or_else(|| DISPLAY_DEVICE_NAME.to_string());
        info!("Creating display {id}");

        let (segment, bdf, resources) = self.pci_resources(
            &id,
            config.pci_common.pci_segment,
            config.pci_common.pci_device_id,
        )?;
        let framebuffer =
            map_framebuffer(&config.path, config.size).map_err(DeviceManagerError::Display)?;
        let display = Arc::new(Mutex::new(
            Display::new(
                id.clone(),
                bdf,
                config.size,
                framebuffer,
                Arc::clone(&self.memory_manager),
                snapshot_from_id(snapshot, &id),
            )
            .map_err(DeviceManagerError::Display)?,
        ));
        let (bars, resources) = self.allocate_pci_bars(
            Arc::clone(&display) as Arc<Mutex<dyn PciDevice>>,
            segment,
            resources,
        )?;
        let base = bars
            .iter()
            .find(|bar| bar.idx() == FRAMEBUFFER_BAR)
            .ok_or(DeviceManagerError::Display(Error::NoFramebufferBar))?
            .addr();
        display
            .lock()
            .unwrap()
            .map(base)
            .map_err(DeviceManagerError::Display)?;

        let mut node = device_node!(id, display);
        node.resources = resources;
        node.pci_bdf = Some(bdf);
        node.pci_device_handle = None;
        self.device_tree.lock().unwrap().insert(id, node);

        self.commit_pci_device(
            Arc::clone(&display) as Arc<dyn BusDeviceSync>,
            Arc::clone(&display) as Arc<Mutex<dyn PciDevice>>,
            segment,
            bdf,
            bars,
        )
    }

    /// Reserves the PCI device ID the display's configuration names.
    pub(super) fn reserve_display_device_id(&self, config: &VmConfig) -> DeviceManagerResult<()> {
        if let Some(display) = &config.display
            && let Some(device_id) = display.pci_common.pci_device_id
        {
            self.pci_segments[usize::from(display.pci_common.pci_segment)]
                .reserve_device_id(device_id)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispi_registers_are_aligned_16_bit_accesses_at_0x500() {
        assert_eq!(dispi_index(0x500, 2), Some(0));
        assert_eq!(dispi_index(0x514, 2), Some(0xa));
        assert_eq!(dispi_index(0x51e, 2), Some(15));
        for (offset, len) in [
            (0x4fe, 2),
            (0x520, 2),
            (0x501, 2),
            (0x500, 1),
            (0x500, 4),
            (0x600, 4),
            (0, 1),
        ] {
            assert_eq!(dispi_index(offset, len), None, "{offset:#x} {len}");
        }
    }
}
