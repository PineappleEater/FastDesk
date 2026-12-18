use std::ffi::c_void;
use std::io;

const AF_INET: u32 = 2;
const TCP_TABLE_OWNER_PID_LISTENER: u32 = 3;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const PORT: u16 = 27995;

#[link(name = "iphlpapi")]
extern "system" {
    fn GetExtendedTcpTable(
        table: *mut c_void,
        size: *mut u32,
        ordered: i32,
        family: u32,
        class: u32,
        reserved: u32,
    ) -> u32;
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Listener {
    Unbound,
    Loopback(u32),
    Conflict,
}

fn listener_from_table(table: &[u32]) -> Listener {
    let Some((&count, rows)) = table.split_first() else {
        return Listener::Conflict;
    };
    let mut listener = Listener::Unbound;
    // MIB_TCPROW_OWNER_PID has six DWORDs. The address and port use network order.
    if count as usize > rows.len() / 6 {
        return Listener::Conflict;
    }
    for row in rows.chunks_exact(6).take(count as usize) {
        if u16::from_be(row[2] as u16) != PORT {
            continue;
        }
        match row[1].to_ne_bytes() {
            [0, 0, 0, 0] => return Listener::Conflict,
            [127, 0, 0, 1] if listener == Listener::Unbound && row[5] != 0 => {
                listener = Listener::Loopback(row[5]);
            }
            [127, 0, 0, 1] => return Listener::Conflict,
            _ => {}
        }
    }
    listener
}

pub(super) fn listener() -> io::Result<Listener> {
    let mut table = Vec::<u32>::new();
    let mut size = 0;
    // Windows can add more listeners between calculating the size and filling the table.
    for _ in 0..4 {
        let buffer = if table.is_empty() {
            std::ptr::null_mut()
        } else {
            table.as_mut_ptr().cast()
        };
        let result = unsafe {
            GetExtendedTcpTable(
                buffer,
                &mut size,
                0,
                AF_INET,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match result {
            0 => return Ok(listener_from_table(&table)),
            ERROR_INSUFFICIENT_BUFFER => table.resize((size as usize).div_ceil(4), 0),
            code => return Err(io::Error::from_raw_os_error(code as i32)),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::WouldBlock,
        "local listener table is changing",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(addr: [u8; 4], port: u16, pid: u32) -> [u32; 6] {
        [
            2,
            u32::from_ne_bytes(addr),
            u32::from(port.to_be()),
            0,
            0,
            pid,
        ]
    }

    #[test]
    fn port_must_have_one_exact_loopback_owner() {
        let loopback = row([127, 0, 0, 1], PORT, 19);
        let unrelated = row([127, 0, 0, 1], PORT + 1, 20);
        let wildcard = row([0, 0, 0, 0], PORT, 20);
        assert_eq!(listener_from_table(&[0]), Listener::Unbound);
        assert_eq!(
            listener_from_table(&[&[1][..], &unrelated].concat()),
            Listener::Unbound
        );
        assert_eq!(
            listener_from_table(&[&[1][..], &loopback].concat()),
            Listener::Loopback(19)
        );
        assert_eq!(
            listener_from_table(&[&[2][..], &loopback, &wildcard].concat()),
            Listener::Conflict
        );
        assert_eq!(
            listener_from_table(&[&[2][..], &loopback, &loopback].concat()),
            Listener::Conflict
        );
        assert_eq!(listener_from_table(&[1]), Listener::Conflict);
    }
}
