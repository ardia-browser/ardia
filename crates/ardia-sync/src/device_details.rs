use super::adapters::DeviceDetails;
use super::host;

pub fn this_device_details(version: String) -> DeviceDetails {
    DeviceDetails {
        version: Some(version),
        os: host::os_label(),
    }
}
