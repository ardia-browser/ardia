#![cfg(target_os = "macos")]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io;
use std::mem::ManuallyDrop;

pub type PortName = u32;
pub type KernReturn = i32;

pub const MACH_PORT_NULL: PortName = 0;
pub const MACH_PORT_DEAD: PortName = !0;
pub const KERN_SUCCESS: KernReturn = 0;

pub const MACH_MSG_TYPE_MOVE_RECEIVE: u32 = 16;
pub const MACH_MSG_TYPE_MOVE_SEND: u32 = 17;
pub const MACH_MSG_TYPE_MOVE_SEND_ONCE: u32 = 18;
pub const MACH_MSG_TYPE_COPY_SEND: u32 = 19;
pub const MACH_MSG_TYPE_MAKE_SEND: u32 = 20;

pub const MACH_MSGH_BITS_COMPLEX: u32 = 0x8000_0000;
pub const MACH_MSG_PORT_DESCRIPTOR: u8 = 0;
pub const MACH_MSG_OOL_DESCRIPTOR: u8 = 1;
pub const MACH_MSG_VIRTUAL_COPY: u8 = 1;

pub const MACH_SEND_MSG: i32 = 0x1;
pub const MACH_RCV_MSG: i32 = 0x2;
pub const MACH_RCV_LARGE: i32 = 0x4;
pub const MACH_RCV_LARGE_IDENTITY: i32 = 0x8;
pub const MACH_SEND_TIMEOUT: i32 = 0x10;
pub const MACH_RCV_TIMEOUT: i32 = 0x100;

pub const MACH_MSG_SUCCESS: KernReturn = 0;
pub const MACH_RCV_TIMED_OUT: KernReturn = 0x1000_4003;
pub const MACH_RCV_TOO_LARGE: KernReturn = 0x1000_4004;
pub const MACH_RCV_INTERRUPTED: KernReturn = 0x1000_4005;
pub const MACH_SEND_TIMED_OUT: KernReturn = 0x1000_0004;
pub const MACH_SEND_INTERRUPTED: KernReturn = 0x1000_0007;

pub const MACH_NOTIFY_NO_SENDERS: i32 = 0o106;
pub const MACH_NOTIFY_SEND_ONCE: i32 = 0o107;
pub const MACH_NOTIFY_DEAD_NAME: i32 = 0o110;

pub const IPC_DATA_MESSAGE_ID: i32 = 0x4950_C001;
pub const IPC_INLINE_DATA_MESSAGE_ID: i32 = 0x4950_C002;
pub const SELF_TASK_NAME_PORT_MESSAGE_ID: i32 = 0x1234_CAFE;
pub const IPC_CHANNEL_PORTS_MESSAGE_ID: i32 = 0x4950_C002;

const MACH_PORT_RIGHT_RECEIVE: u32 = 1;
const MACH_PORT_LIMITS_INFO: i32 = 1;
const MACH_PORT_LIMITS_INFO_COUNT: u32 = 1;
const MACH_PORT_QLIMIT_MAX: i32 = 1024;

const HEADER_SIZE: usize = 24;
const BODY_SIZE: usize = 4;
const PORT_DESCRIPTOR_SIZE: usize = 12;
const OOL_DESCRIPTOR_SIZE: usize = 16;
const INLINE_PAYLOAD_HEADER_SIZE: usize = 4;
const INLINE_MESSAGE_MAX_SIZE: usize = 4096;
const TRAILER_SIZE: usize = 8;
const DEFAULT_RECEIVE_BUFFER_SIZE: usize = 65536;
const BOOTSTRAP_REQUEST_SIZE: usize = HEADER_SIZE + BODY_SIZE + PORT_DESCRIPTOR_SIZE;
const AUDIT_TRAILER_SIZE: usize = 52;
const MACH_RCV_TRAILER_AUDIT: i32 = 3;
const PID_OFFSET_IN_AUDIT_TRAILER: usize = 20 + 5 * size_of::<u32>();

unsafe extern "C" {
    static mach_task_self_: PortName;
    static bootstrap_port: PortName;

    fn mach_msg(
        message: *mut c_void,
        option: i32,
        send_size: u32,
        receive_size: u32,
        receive_name: PortName,
        timeout: u32,
        notify: PortName,
    ) -> KernReturn;
    fn mach_msg_destroy(message: *mut c_void);
    fn mach_port_allocate(task: PortName, right: u32, name: *mut PortName) -> KernReturn;
    fn mach_port_insert_right(
        task: PortName,
        name: PortName,
        right: PortName,
        right_type: u32,
    ) -> KernReturn;
    fn mach_port_deallocate(task: PortName, name: PortName) -> KernReturn;
    fn mach_port_mod_refs(task: PortName, name: PortName, right: u32, delta: i32) -> KernReturn;
    fn mach_port_set_attributes(
        task: PortName,
        name: PortName,
        flavor: i32,
        info: *mut i32,
        count: u32,
    ) -> KernReturn;
    fn mach_port_request_notification(
        task: PortName,
        name: PortName,
        message_id: i32,
        sync: u32,
        notify: PortName,
        notify_type: u32,
        previous: *mut PortName,
    ) -> KernReturn;
    fn vm_deallocate(task: PortName, address: usize, size: usize) -> KernReturn;
    fn mach_error_string(error: KernReturn) -> *const c_char;
    fn bootstrap_register(
        bootstrap: PortName,
        service_name: *mut c_char,
        service_port: PortName,
    ) -> KernReturn;
    fn fileport_makefd(port: PortName) -> c_int;
}

fn task_self() -> PortName {
    unsafe { mach_task_self_ }
}

pub fn error_string(code: KernReturn) -> String {
    unsafe { CStr::from_ptr(mach_error_string(code)) }
        .to_string_lossy()
        .into_owned()
}

fn kernel_io_error(step: &str, code: KernReturn) -> io::Error {
    io::Error::other(format!("{step}: {} ({code:#x})", error_string(code)))
}

fn is_valid(name: PortName) -> bool {
    name != MACH_PORT_NULL && name != MACH_PORT_DEAD
}

fn msgh_bits(remote: u32, local: u32) -> u32 {
    remote | (local << 8)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortRight {
    Receive,
    Send,
    SendOnce,
}

#[derive(Debug)]
pub struct MachPort {
    name: PortName,
    right: PortRight,
}

impl MachPort {
    pub fn allocate_receive_right() -> io::Result<Self> {
        let mut name = MACH_PORT_NULL;
        let result =
            unsafe { mach_port_allocate(task_self(), MACH_PORT_RIGHT_RECEIVE, &raw mut name) };
        if result != KERN_SUCCESS {
            return Err(kernel_io_error("mach_port_allocate", result));
        }
        Ok(Self {
            name,
            right: PortRight::Receive,
        })
    }

    pub fn adopt(name: PortName, right: PortRight) -> Self {
        Self { name, right }
    }

    pub fn name(&self) -> PortName {
        self.name
    }

    pub fn make_send_right(&self) -> io::Result<Self> {
        debug_assert_eq!(self.right, PortRight::Receive);
        let result = unsafe {
            mach_port_insert_right(task_self(), self.name, self.name, MACH_MSG_TYPE_MAKE_SEND)
        };
        if result != KERN_SUCCESS {
            return Err(kernel_io_error("mach_port_insert_right", result));
        }
        Ok(Self {
            name: self.name,
            right: PortRight::Send,
        })
    }

    pub fn raise_queue_limit(&self) {
        debug_assert_eq!(self.right, PortRight::Receive);
        let mut limit = MACH_PORT_QLIMIT_MAX;
        unsafe {
            mach_port_set_attributes(
                task_self(),
                self.name,
                MACH_PORT_LIMITS_INFO,
                &raw mut limit,
                MACH_PORT_LIMITS_INFO_COUNT,
            );
        }
    }

    pub fn request_no_senders_notification(&self) -> io::Result<()> {
        debug_assert_eq!(self.right, PortRight::Receive);
        let mut previous = MACH_PORT_NULL;
        let result = unsafe {
            mach_port_request_notification(
                task_self(),
                self.name,
                MACH_NOTIFY_NO_SENDERS,
                0,
                self.name,
                21,
                &raw mut previous,
            )
        };
        if result != KERN_SUCCESS {
            return Err(kernel_io_error("mach_port_request_notification", result));
        }
        if is_valid(previous) {
            drop(Self::adopt(previous, PortRight::SendOnce));
        }
        Ok(())
    }

    pub fn into_fd(self) -> io::Result<std::os::fd::OwnedFd> {
        use std::os::fd::FromRawFd;
        let fd = unsafe { fileport_makefd(self.name) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        unsafe {
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            Ok(std::os::fd::OwnedFd::from_raw_fd(fd))
        }
    }
}

impl Drop for MachPort {
    fn drop(&mut self) {
        if !is_valid(self.name) {
            return;
        }
        unsafe {
            match self.right {
                PortRight::Send | PortRight::SendOnce => {
                    mach_port_deallocate(task_self(), self.name);
                }
                PortRight::Receive => {
                    mach_port_mod_refs(task_self(), self.name, MACH_PORT_RIGHT_RECEIVE, -1);
                }
            }
        }
    }
}

pub struct MessageBuffer {
    words: Vec<u64>,
}

impl MessageBuffer {
    pub fn new(size: usize) -> Self {
        Self {
            words: vec![0; size.div_ceil(8)],
        }
    }

    fn ensure_size(&mut self, size: usize) {
        if self.words.len() * 8 < size {
            self.words.resize(size.div_ceil(8), 0);
        }
    }

    fn size(&self) -> usize {
        self.words.len() * 8
    }

    fn shrink_if_large(&mut self) {
        if self.size() > DEFAULT_RECEIVE_BUFFER_SIZE {
            *self = Self::new(DEFAULT_RECEIVE_BUFFER_SIZE);
        }
    }

    fn bytes(&self) -> &[u8] {
        unsafe { self.words.align_to::<u8>().1 }
    }

    fn bytes_mut(&mut self) -> &mut [u8] {
        unsafe { self.words.align_to_mut::<u8>().1 }
    }

    fn header_ptr(&mut self) -> *mut c_void {
        self.words.as_mut_ptr().cast::<c_void>()
    }
}

struct MessageResources<'a>(&'a mut MessageBuffer);

impl Drop for MessageResources<'_> {
    fn drop(&mut self) {
        unsafe { mach_msg_destroy(self.0.header_ptr()) };
    }
}

fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_ne_bytes());
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn write_header(bytes: &mut [u8], bits: u32, size: usize, remote_port: PortName, id: i32) {
    write_u32(bytes, 0, bits);
    write_u32(bytes, 4, size as u32);
    write_u32(bytes, 8, remote_port);
    write_u32(bytes, 12, MACH_PORT_NULL);
    write_u32(bytes, 16, MACH_PORT_NULL);
    write_u32(bytes, 20, id as u32);
}

fn round_message_size(size: usize) -> usize {
    size.next_multiple_of(size_of::<u32>())
}

pub fn register_bootstrap_service(receive_right: &MachPort, service_name: &str) -> io::Result<()> {
    if service_name.len() > 127 {
        return Err(io::Error::from_raw_os_error(libc::E2BIG));
    }
    let c_name = CString::new(service_name)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid service name"))?;
    let result = unsafe {
        bootstrap_register(
            bootstrap_port,
            c_name.as_ptr().cast_mut(),
            receive_right.name(),
        )
    };
    if result != KERN_SUCCESS {
        return Err(kernel_io_error("bootstrap_register", result));
    }
    Ok(())
}

pub struct BootstrapRequest {
    pub pid: i32,
    pub _task_name_port: MachPort,
    pub reply_port: Option<MachPort>,
}

pub fn receive_bootstrap_request(
    server_port: &MachPort,
    timeout_ms: u32,
) -> io::Result<Option<BootstrapRequest>> {
    let mut buffer = MessageBuffer::new(BOOTSTRAP_REQUEST_SIZE + AUDIT_TRAILER_SIZE);
    let capacity = buffer.size() as u32;
    let result = unsafe {
        mach_msg(
            buffer.header_ptr(),
            MACH_RCV_MSG | MACH_RCV_TIMEOUT | (MACH_RCV_TRAILER_AUDIT << 24),
            0,
            capacity,
            server_port.name(),
            timeout_ms,
            MACH_PORT_NULL,
        )
    };
    if result == MACH_RCV_TIMED_OUT || result == MACH_RCV_INTERRUPTED {
        return Ok(None);
    }
    if result != MACH_MSG_SUCCESS {
        return Err(kernel_io_error("receive_bootstrap_request", result));
    }
    let resources = MessageResources(&mut buffer);
    let bytes = resources.0.bytes_mut();
    let bits = read_u32(bytes, 0).unwrap_or(0);
    let size = read_u32(bytes, 4).unwrap_or(0) as usize;
    let reply_port = read_u32(bytes, 8).unwrap_or(MACH_PORT_NULL);
    let id = read_u32(bytes, 20).unwrap_or(0) as i32;
    let descriptor_offset = HEADER_SIZE + BODY_SIZE;
    let descriptor_bits = read_u32(bytes, descriptor_offset + 8).unwrap_or(0);
    let descriptor_type = (descriptor_bits >> 24) as u8;
    let descriptor_disp = (descriptor_bits >> 16) & 0xff;
    let valid = id == SELF_TASK_NAME_PORT_MESSAGE_ID
        && bits & MACH_MSGH_BITS_COMPLEX != 0
        && size == BOOTSTRAP_REQUEST_SIZE
        && read_u32(bytes, HEADER_SIZE) == Some(1)
        && descriptor_type == MACH_MSG_PORT_DESCRIPTOR
        && descriptor_disp == MACH_MSG_TYPE_MOVE_SEND;
    if !valid {
        return Ok(None);
    }
    let pid =
        read_u32(bytes, BOOTSTRAP_REQUEST_SIZE + PID_OFFSET_IN_AUDIT_TRAILER).unwrap_or(0) as i32;
    let task_name_port = read_u32(bytes, descriptor_offset).unwrap_or(MACH_PORT_NULL);
    write_u32(bytes, descriptor_offset, MACH_PORT_NULL);
    write_u32(bytes, 8, MACH_PORT_NULL);
    drop(resources);
    Ok(Some(BootstrapRequest {
        pid,
        _task_name_port: MachPort::adopt(task_name_port, PortRight::Send),
        reply_port: (reply_port != MACH_PORT_NULL)
            .then(|| MachPort::adopt(reply_port, PortRight::SendOnce)),
    }))
}

pub fn send_transport_ports_to_child(
    reply_port: MachPort,
    receive_right: MachPort,
    send_right: MachPort,
) -> io::Result<()> {
    const REPLY_SIZE: usize = HEADER_SIZE + BODY_SIZE + 2 * PORT_DESCRIPTOR_SIZE;
    const SEND_TIMEOUT_MS: u32 = 5000;

    let reply_port = ManuallyDrop::new(reply_port);
    let receive_right = ManuallyDrop::new(receive_right);
    let send_right = ManuallyDrop::new(send_right);

    let mut reply = MessageBuffer::new(REPLY_SIZE);
    {
        let bytes = reply.bytes_mut();
        write_header(
            bytes,
            msgh_bits(MACH_MSG_TYPE_MOVE_SEND_ONCE, 0) | MACH_MSGH_BITS_COMPLEX,
            REPLY_SIZE,
            reply_port.name(),
            IPC_CHANNEL_PORTS_MESSAGE_ID,
        );
        write_u32(bytes, HEADER_SIZE, 2);
        let mut offset = HEADER_SIZE + BODY_SIZE;
        for (name, disposition) in [
            (receive_right.name(), MACH_MSG_TYPE_MOVE_RECEIVE),
            (send_right.name(), MACH_MSG_TYPE_MOVE_SEND),
        ] {
            write_u32(bytes, offset, name);
            write_u32(
                bytes,
                offset + 8,
                (disposition << 16) | (u32::from(MACH_MSG_PORT_DESCRIPTOR) << 24),
            );
            offset += PORT_DESCRIPTOR_SIZE;
        }
    }
    let result = unsafe {
        mach_msg(
            reply.header_ptr(),
            MACH_SEND_MSG | MACH_SEND_TIMEOUT,
            REPLY_SIZE as u32,
            0,
            MACH_PORT_NULL,
            SEND_TIMEOUT_MS,
            MACH_PORT_NULL,
        )
    };
    if result != MACH_MSG_SUCCESS {
        unsafe { mach_msg_destroy(reply.header_ptr()) };
        return Err(kernel_io_error("send_transport_ports_to_child", result));
    }
    Ok(())
}

pub fn send_data_message(destination: &MachPort, payload: &[u8]) -> io::Result<()> {
    let inline_size = round_message_size(HEADER_SIZE + INLINE_PAYLOAD_HEADER_SIZE + payload.len());
    let send_inline = inline_size <= INLINE_MESSAGE_MAX_SIZE;
    let message_size = if send_inline {
        inline_size
    } else {
        round_message_size(HEADER_SIZE + BODY_SIZE + OOL_DESCRIPTOR_SIZE)
    };
    let mut buffer = MessageBuffer::new(message_size);
    {
        let bytes = buffer.bytes_mut();
        bytes[..message_size].fill(0);
        let id = if send_inline {
            IPC_INLINE_DATA_MESSAGE_ID
        } else {
            IPC_DATA_MESSAGE_ID
        };
        let mut bits = msgh_bits(MACH_MSG_TYPE_COPY_SEND, 0);
        if !send_inline {
            bits |= MACH_MSGH_BITS_COMPLEX;
        }
        write_header(bytes, bits, message_size, destination.name(), id);
        if send_inline {
            write_u32(bytes, HEADER_SIZE, payload.len() as u32);
            bytes[HEADER_SIZE + INLINE_PAYLOAD_HEADER_SIZE
                ..HEADER_SIZE + INLINE_PAYLOAD_HEADER_SIZE + payload.len()]
                .copy_from_slice(payload);
        } else {
            write_u32(bytes, HEADER_SIZE, 1);
            let offset = HEADER_SIZE + BODY_SIZE;
            bytes[offset..offset + 8].copy_from_slice(&(payload.as_ptr() as u64).to_ne_bytes());
            write_u32(
                bytes,
                offset + 8,
                (u32::from(MACH_MSG_VIRTUAL_COPY) << 8)
                    | (u32::from(MACH_MSG_OOL_DESCRIPTOR) << 24),
            );
            write_u32(bytes, offset + 12, payload.len() as u32);
        }
    }
    let result = unsafe {
        mach_msg(
            buffer.header_ptr(),
            MACH_SEND_MSG | MACH_SEND_TIMEOUT,
            message_size as u32,
            0,
            MACH_PORT_NULL,
            5000,
            MACH_PORT_NULL,
        )
    };
    if result == MACH_MSG_SUCCESS {
        return Ok(());
    }
    if result == MACH_SEND_TIMED_OUT || result == MACH_SEND_INTERRUPTED {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            error_string(result),
        ));
    }
    Err(kernel_io_error("send_data_message", result))
}

pub struct ReceivedIpcMessage {
    pub payload: Vec<u8>,
    pub ports: Vec<MachPort>,
}

pub enum ReceivePoll {
    Message(ReceivedIpcMessage),
    TimedOut,
    PeerClosed,
}

pub fn receive_data_message(
    buffer: &mut MessageBuffer,
    receive_port: &MachPort,
    timeout_ms: u32,
) -> io::Result<ReceivePoll> {
    let options = MACH_RCV_MSG | MACH_RCV_LARGE | MACH_RCV_LARGE_IDENTITY | MACH_RCV_TIMEOUT;
    let mut result = unsafe {
        mach_msg(
            buffer.header_ptr(),
            options,
            0,
            buffer.size() as u32,
            receive_port.name(),
            timeout_ms,
            MACH_PORT_NULL,
        )
    };
    while result == MACH_RCV_TOO_LARGE {
        let needed = read_u32(buffer.bytes(), 4).unwrap_or(0) as usize + TRAILER_SIZE;
        let next = needed.max(buffer.size() * 2);
        buffer.ensure_size(next);
        result = unsafe {
            mach_msg(
                buffer.header_ptr(),
                options,
                0,
                buffer.size() as u32,
                receive_port.name(),
                timeout_ms,
                MACH_PORT_NULL,
            )
        };
    }
    if result == MACH_RCV_TIMED_OUT || result == MACH_RCV_INTERRUPTED {
        buffer.shrink_if_large();
        return Ok(ReceivePoll::TimedOut);
    }
    if result != MACH_MSG_SUCCESS {
        buffer.shrink_if_large();
        return Err(kernel_io_error("receive_data_message", result));
    }
    let parsed = parse_received_message(buffer);
    buffer.shrink_if_large();
    parsed
}

fn right_for_disposition(disposition: u32) -> PortRight {
    match disposition {
        MACH_MSG_TYPE_MOVE_RECEIVE => PortRight::Receive,
        MACH_MSG_TYPE_MOVE_SEND_ONCE => PortRight::SendOnce,
        _ => PortRight::Send,
    }
}

fn parse_received_message(buffer: &mut MessageBuffer) -> io::Result<ReceivePoll> {
    let resources = MessageResources(buffer);
    let bytes = resources.0.bytes_mut();
    let bits = read_u32(bytes, 0).unwrap_or(0);
    let size = read_u32(bytes, 4).unwrap_or(0) as usize;
    let id = read_u32(bytes, 20).unwrap_or(0) as i32;
    if id == MACH_NOTIFY_NO_SENDERS {
        return Ok(ReceivePoll::PeerClosed);
    }
    if id == MACH_NOTIFY_SEND_ONCE || id == MACH_NOTIFY_DEAD_NAME {
        return Ok(ReceivePoll::TimedOut);
    }
    if id != IPC_DATA_MESSAGE_ID && id != IPC_INLINE_DATA_MESSAGE_ID {
        return Ok(ReceivePoll::TimedOut);
    }
    if size > bytes.len() || size < HEADER_SIZE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid Mach message size",
        ));
    }
    let bytes = &mut bytes[..size];
    let mut ports = Vec::new();
    let mut offset = HEADER_SIZE;
    let mut ool_payload: Option<Vec<u8>> = None;

    if bits & MACH_MSGH_BITS_COMPLEX != 0 {
        let descriptor_count = read_u32(bytes, offset).unwrap_or(0) as usize;
        offset += BODY_SIZE;
        let port_count = if id == IPC_DATA_MESSAGE_ID {
            descriptor_count.checked_sub(1).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "missing OOL descriptor")
            })?
        } else {
            descriptor_count
        };
        for _ in 0..port_count {
            let name = read_u32(bytes, offset).unwrap_or(MACH_PORT_NULL);
            let descriptor_bits = read_u32(bytes, offset + 8).unwrap_or(0);
            let disposition = (descriptor_bits >> 16) & 0xff;
            if (descriptor_bits >> 24) as u8 != MACH_MSG_PORT_DESCRIPTOR {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "malformed port descriptor",
                ));
            }
            if name != MACH_PORT_NULL {
                ports.push(MachPort::adopt(name, right_for_disposition(disposition)));
                write_u32(bytes, offset, MACH_PORT_NULL);
            }
            offset += PORT_DESCRIPTOR_SIZE;
        }
        if id == IPC_DATA_MESSAGE_ID {
            let addr_bytes: [u8; 8] = bytes
                .get(offset..offset + 8)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "short OOL descriptor"))?
                .try_into()
                .unwrap_or([0; 8]);
            let address = u64::from_ne_bytes(addr_bytes) as usize;
            let descriptor_bits = read_u32(bytes, offset + 8).unwrap_or(0);
            let payload_size = read_u32(bytes, offset + 12).unwrap_or(0) as usize;
            if (descriptor_bits >> 24) as u8 != MACH_MSG_OOL_DESCRIPTOR {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "malformed OOL descriptor",
                ));
            }
            let copied = if payload_size == 0 || address == 0 {
                Vec::new()
            } else {
                let slice =
                    unsafe { std::slice::from_raw_parts(address as *const u8, payload_size) };
                slice.to_vec()
            };
            if address != 0 && payload_size > 0 {
                unsafe {
                    vm_deallocate(task_self(), address, payload_size);
                }
            }
            bytes[offset..offset + 8].fill(0);
            write_u32(bytes, offset + 12, 0);
            ool_payload = Some(copied);
        }
    } else if id == IPC_DATA_MESSAGE_ID {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "OOL message missing complex flag",
        ));
    }

    let payload = match ool_payload {
        Some(data) => data,
        None => {
            let payload_size = read_u32(bytes, offset).unwrap_or(0) as usize;
            offset += INLINE_PAYLOAD_HEADER_SIZE;
            if payload_size > size.saturating_sub(offset) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "inline payload exceeds Mach message size",
                ));
            }
            bytes[offset..offset + payload_size].to_vec()
        }
    };
    Ok(ReceivePoll::Message(ReceivedIpcMessage { payload, ports }))
}
