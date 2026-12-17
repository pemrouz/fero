//! Member names, peer ids and who dials (spec/SHELL.md 2.7, "As built at
//! H5").
//!
//! Every member works out every other's name from the founding settings,
//! the project and `hosts`, so a member's `HELLO` is checked with no
//! exchange. A **member name** is two FNV-1a 64 hashes over the project and
//! the member's address as `hosts` writes it: `kernel::resource_id`, the
//! very function that makes a resource's id from its project and its name.
//! A member's **peer id**, its Raft id, is the name's first eight bytes,
//! low byte first. Of two members, the one whose name is lower, its 16
//! bytes compared in order, dials the other.

use std::net::SocketAddr;

use crate::Refused;

/// One member of the cluster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Its address, as `hosts` writes it.
    pub text: String,
    /// The same address, read.
    pub address: SocketAddr,
    /// Its member name, which its `HELLO` carries (SHAPES 7.3 field 5).
    pub name: [u8; 16],
    /// Its peer id: the name's first eight bytes.
    pub peer: u64,
}

/// The cluster as `hosts` gives it, and which member this server is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cluster {
    /// The project, which every peer's `HELLO` must name (`links.2`).
    pub project: String,
    /// The members, in `hosts`' order.
    pub members: Vec<Member>,
    /// This server's place among them.
    pub me: usize,
}

/// The member name of `address` in `project`.
#[must_use]
pub fn name(project: &str, address: &str) -> [u8; 16] {
    kernel::resource_id(project, address)
}

/// A member name's peer id: its first eight bytes, low byte first.
#[must_use]
pub fn peer(name: &[u8; 16]) -> u64 {
    let mut first = [0; 8];
    first.copy_from_slice(&name[..8]);
    u64::from_le_bytes(first)
}

impl Cluster {
    /// The cluster of `hosts` in `project`, this server the one at `me`.
    ///
    /// # Errors
    /// `config` (120), naming `hosts`: for an entry that is not an IP
    /// address and a port, `me` past the list, two entries with one name
    /// or one peer id, or a peer id of 0.
    pub fn new(project: &str, hosts: &[&str], me: usize) -> Result<Cluster, Refused> {
        let bad = |why: String| Err(Refused::config(format!("hosts: {why}")));
        let mut members: Vec<Member> = Vec::with_capacity(hosts.len());
        for text in hosts {
            let Ok(address) = text.parse::<SocketAddr>() else {
                return bad(format!("{text:?} is not an IP address and a port; slice 1 looks up no names"));
            };
            let n = name(project, text);
            let p = peer(&n);
            if p == 0 {
                return bad(format!("{text:?} gives a peer id of 0, which Raft does not take"));
            }
            if let Some(m) = members.iter().find(|m| m.name == n || m.peer == p) {
                return bad(format!("{text:?} and {:?} give one member name or one peer id", m.text));
            }
            members.push(Member { text: (*text).to_string(), address, name: n, peer: p });
        }
        if me >= members.len() {
            return bad(format!("this server's place, {me}, is past the {} entries", members.len()));
        }
        Ok(Cluster { project: project.to_string(), members, me })
    }

    /// This server.
    #[must_use]
    pub fn mine(&self) -> &Member {
        &self.members[self.me]
    }

    /// The member named `name`, and its place, if it is one of the list.
    #[must_use]
    pub fn by_name(&self, name: &[u8; 16]) -> Option<(usize, &Member)> {
        self.members.iter().enumerate().find(|(_, m)| &m.name == name)
    }

    /// Whether this server dials member `k`: its name is lower than `k`'s.
    #[must_use]
    pub fn dials(&self, k: usize) -> bool {
        k != self.me && self.members.get(k).is_some_and(|m| self.mine().name < m.name)
    }

    /// The members as Node takes them (`NodeOpts.members`): each its peer
    /// id, its member name and its address.
    #[must_use]
    pub fn for_node(&self) -> Vec<wire::answer::Member<'_>> {
        self.members.iter().map(|m| wire::answer::Member { peer: m.peer, id: m.name, address: &m.text }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOSTS: [&str; 3] = ["127.0.0.1:7001", "127.0.0.1:7002", "127.0.0.1:7003"];

    #[test]
    fn a_name_is_the_resource_id_of_the_address() {
        let c = Cluster::new("shop", &HOSTS, 1).unwrap();
        for (m, h) in c.members.iter().zip(HOSTS) {
            assert_eq!(m.name, kernel::resource_id("shop", h));
            assert_eq!(m.peer, u64::from_le_bytes(m.name[..8].try_into().unwrap()));
        }
        // Another project gives other names for the same addresses.
        let other = Cluster::new("shop2", &HOSTS, 1).unwrap();
        assert!(c.members.iter().zip(&other.members).all(|(a, b)| a.name != b.name));
    }

    #[test]
    fn exactly_one_of_each_pair_dials() {
        for me in 0..3 {
            let c = Cluster::new("shop", &HOSTS, me).unwrap();
            assert!(!c.dials(me));
            for k in 0..3 {
                if k != me {
                    let other = Cluster::new("shop", &HOSTS, k).unwrap();
                    assert_ne!(c.dials(k), other.dials(me), "{me} and {k}");
                }
            }
        }
    }

    #[test]
    fn a_bad_list_refuses_config_naming_hosts() {
        for (hosts, me) in [
            (&["127.0.0.1:7001", "localhost:7002"][..], 0),
            (&["127.0.0.1:7001", "127.0.0.1:7001"][..], 0),
            (&["127.0.0.1:7001"][..], 1),
            (&["127.0.0.1"][..], 0),
        ] {
            let r = Cluster::new("shop", hosts, me).unwrap_err();
            assert_eq!((r.name, r.code), ("config", 120), "{hosts:?}");
            assert!(r.why.starts_with("hosts: "), "{}", r.why);
        }
    }

    #[test]
    fn node_takes_the_members_as_named() {
        let c = Cluster::new("shop", &HOSTS, 2).unwrap();
        let m = c.for_node();
        assert_eq!(m.len(), 3);
        assert_eq!((m[2].peer, m[2].id, m[2].address), (c.mine().peer, c.mine().name, HOSTS[2]));
        assert_eq!(c.by_name(&c.members[0].name).map(|(k, _)| k), Some(0));
        assert_eq!(c.by_name(&[7; 16]), None);
    }
}
