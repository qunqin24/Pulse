//! The charge of connected Bluetooth devices, from their device nodes. Neither
//! property below is in Microsoft's documentation: Windows' own settings page
//! shows the first, and both are what other open-source tray programs read. A
//! device whose driver sets neither is not listed.
#![allow(unsafe_code)]

use crate::machine::BluetoothNode;
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA,
                SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
                SetupDiGetDevicePropertyW,
            },
            Properties::{
                DEVPKEY_Device_ContainerId, DEVPKEY_Device_FriendlyName, DEVPKEY_Device_InstanceId,
                DEVPKEY_NAME, DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_GUID,
                DEVPROP_TYPE_STRING, DEVPROPTYPE,
            },
        },
        Foundation::DEVPROPKEY,
    },
    core::GUID,
};

/// The enumerators under which Bluetooth devices and their services are.
const ENUMERATORS: [&str; 4] = ["BTHENUM", "BTHLE", "BTHLEDevice", "BTHHFENUM"];
/// Percent, a byte.
const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
const CONNECTED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
    pid: 15,
};

struct List(HDEVINFO);

impl Drop for List {
    fn drop(&mut self) {
        // SAFETY: the list was returned to us and is destroyed once.
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

impl List {
    /// The property's bytes, when it is there and of this type.
    fn property(
        &self,
        device: &SP_DEVINFO_DATA,
        key: &DEVPROPKEY,
        expected: DEVPROPTYPE,
    ) -> Option<Vec<u8>> {
        let mut kind: DEVPROPTYPE = 0;
        let mut buffer = [0u8; 1024];
        let mut needed = 0u32;
        // SAFETY: the list is open, `device` came from it, and the buffer's size
        // is what is passed.
        let read = unsafe {
            SetupDiGetDevicePropertyW(
                self.0,
                device,
                key,
                &mut kind,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut needed,
                0,
            )
        };
        (read != 0 && kind == expected)
            .then(|| buffer.get(..needed as usize).map(<[u8]>::to_vec))
            .flatten()
    }

    fn text(&self, device: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
        let bytes = self.property(device, key, DEVPROP_TYPE_STRING)?;
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|unit| *unit != 0)
            .collect();
        let text = String::from_utf16_lossy(&units);
        (!text.is_empty()).then_some(text)
    }
}

pub(crate) fn nodes() -> Vec<BluetoothNode> {
    let mut nodes = Vec::new();
    for enumerator in ENUMERATORS {
        let name: Vec<u16> = enumerator.encode_utf16().chain([0]).collect();
        // SAFETY: a null class with DIGCF_ALLCLASSES asks for every class of the
        // named enumerator; the name ends in a zero.
        let handle = unsafe {
            SetupDiGetClassDevsW(
                null(),
                name.as_ptr(),
                null_mut(),
                DIGCF_PRESENT | DIGCF_ALLCLASSES,
            )
        };
        // INVALID_HANDLE_VALUE.
        if handle == -1 {
            continue;
        }
        let list = List(handle);
        for index in 0.. {
            let mut device = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            // SAFETY: the list is open and `device` states its own size.
            if unsafe { SetupDiEnumDeviceInfo(list.0, index, &mut device) } == 0 {
                break;
            }
            let (Some(instance), Some(container)) = (
                list.text(&device, &DEVPKEY_Device_InstanceId),
                list.property(&device, &DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID),
            ) else {
                continue;
            };
            nodes.push(BluetoothNode {
                instance,
                container: container.iter().map(|byte| format!("{byte:02x}")).collect(),
                name: list
                    .text(&device, &DEVPKEY_Device_FriendlyName)
                    .or_else(|| list.text(&device, &DEVPKEY_NAME)),
                battery: list
                    .property(&device, &BATTERY, DEVPROP_TYPE_BYTE)
                    .and_then(|bytes| bytes.first().copied()),
                connected: list
                    .property(&device, &CONNECTED, DEVPROP_TYPE_BOOLEAN)
                    .and_then(|bytes| bytes.first().map(|byte| *byte != 0)),
            });
        }
    }
    nodes
}
