//! Just enough NBT to read and write the server list. Everything else about NBT lives in the
//! worlds crate, which this crate does not depend on.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub name: String,
    pub address: String,
}

struct Reader<'a> {
    b: &'a [u8],
    depth: u32,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.b.split_at_checked(n)?;
        self.b = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn len(&mut self) -> Option<usize> {
        usize::try_from(i32::from_be_bytes(self.take(4)?.try_into().ok()?)).ok()
    }
    fn string(&mut self) -> Option<String> {
        let n = u16::from_be_bytes(self.take(2)?.try_into().ok()?) as usize;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn skip(&mut self, tag: u8) -> Option<()> {
        self.depth += 1;
        if self.depth > 64 {
            return None;
        }
        match tag {
            1 => drop(self.take(1)?),
            2 => drop(self.take(2)?),
            3 | 5 => drop(self.take(4)?),
            4 | 6 => drop(self.take(8)?),
            7 => {
                let n = self.len()?;
                self.take(n)?;
            }
            8 => drop(self.string()?),
            9 => {
                let t = self.u8()?;
                for _ in 0..self.len()? {
                    if t == 0 {
                        break;
                    }
                    self.skip(t)?;
                }
            }
            10 => loop {
                let t = self.u8()?;
                if t == 0 {
                    break;
                }
                self.string()?;
                self.skip(t)?;
            },
            11 | 12 => {
                let n = self.len()?.checked_mul(if tag == 11 { 4 } else { 8 })?;
                self.take(n)?;
            }
            _ => return None,
        }
        self.depth -= 1;
        Some(())
    }
}

/// Servers of a `servers.dat`, without the hidden ones. Anything unreadable ends the list.
pub fn read_servers(bytes: &[u8]) -> Vec<Server> {
    let mut out = vec![];
    let mut r = Reader { b: bytes, depth: 0 };
    let _ = read_into(&mut r, &mut out);
    out
}

fn read_into(r: &mut Reader, out: &mut Vec<Server>) -> Option<()> {
    (r.u8()? == 10).then_some(())?;
    r.string()?;
    loop {
        let tag = r.u8()?;
        if tag == 0 {
            return Some(());
        }
        let name = r.string()?;
        if name != "servers" || tag != 9 {
            r.skip(tag)?;
            continue;
        }
        if r.u8()? != 10 {
            return None;
        }
        for _ in 0..r.len()? {
            let (mut s, mut hidden) = (Server { name: String::new(), address: String::new() }, false);
            loop {
                let t = r.u8()?;
                if t == 0 {
                    break;
                }
                let key = r.string()?;
                match (key.as_str(), t) {
                    ("name", 8) => s.name = r.string()?,
                    ("ip", 8) => s.address = r.string()?,
                    ("hidden", 1) => hidden = r.u8()? != 0,
                    _ => r.skip(t)?,
                }
            }
            if !hidden && !s.address.is_empty() {
                out.push(s);
            }
        }
    }
}

pub fn write_servers(list: &[Server]) -> Vec<u8> {
    let mut out = vec![10, 0, 0, 9];
    let string = |out: &mut Vec<u8>, s: &str| {
        let s: String = s.chars().take(1000).collect();
        out.extend((s.len() as u16).to_be_bytes());
        out.extend(s.as_bytes());
    };
    string(&mut out, "servers");
    out.push(10);
    out.extend((list.len() as i32).to_be_bytes());
    for s in list {
        for (k, v) in [("name", &s.name), ("ip", &s.address)] {
            out.push(8);
            string(&mut out, k);
            string(&mut out, v);
        }
        out.push(0);
    }
    out.push(0);
    out
}

/// Since 26.4 an address can carry an invitation code, `id@host` or `host?_id=...`. It is a
/// password in all but name, so it stays here.
pub fn public_address(address: &str) -> String {
    let a = address.rsplit_once('@').map_or(address, |(_, h)| h);
    a.split('?').next().unwrap_or(a).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_garbage() {
        let list = vec![
            Server { name: "Mine ☺".into(), address: "play.example.org:25566".into() },
            Server { name: "B".into(), address: "b".into() },
        ];
        let bytes = write_servers(&list);
        assert_eq!(read_servers(&bytes), list);
        for cut in 0..bytes.len() {
            read_servers(&bytes[..cut]);
        }
        assert!(read_servers(&[10, 0, 0, 9, 0, 7]).is_empty());
        assert_eq!(public_address("code@play.example.org:1?_id=x"), "play.example.org:1");
    }
}
