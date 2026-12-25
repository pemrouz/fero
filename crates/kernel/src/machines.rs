//! Node's half of the table of machines (spec/HEAL.md 2.1; the table is
//! `members.rs`): the table made from `NodeOpts.members`, fed by each
//! member link's up and down, its frames, its `PING`s and the ticks; the
//! copies' voters taken from it once each host has a row; and health's
//! machine rows (SHAPES 10.5).

use alloc::vec::Vec;

use wire::num::{put_u32, put_u64, put_varint};

use crate::members::{Host, Machines, Opts, Who};
use crate::node::{Node, NodeOpts, IN};

/// `evict.after`, in milliseconds: a machine silent longer is gone to
/// this server (HEAL 2.1, `link-pings.3`).
pub(crate) const EVICT_MS: u64 = 600_000;

/// A dial's time, in milliseconds: a dial no link answered within it is
/// asked again (HEAL 2.5, "Who dials").
pub(crate) const DIAL_MS: u64 = 1_000;

/// The table of a Node made with `o`: the hosts `o.members` names, each
/// with its disk id from `o.disks` where the caller gives one.
pub(crate) fn table(o: &NodeOpts<'_>) -> Machines {
    let hosts: Vec<Host<'_>> = (0..)
        .zip(o.members)
        .map(|(k, m)| Host { name: m.id, address: m.address, peer: m.peer, disk: o.disks.get(k).copied().flatten() })
        .collect();
    let address = o.members.iter().find(|m| m.id == o.member).map_or("", |m| m.address);
    let me = Who { name: o.member, disk: o.disk };
    Machines::new(&Opts { me, address, hosts: &hosts, evict_ms: EVICT_MS, dial_ms: DIAL_MS })
}

impl Node {
    /// The table's rows the drive does not hold yet go to it, by number;
    /// the hosts with a row are a check's members; and once each host has
    /// a row the copies' voters are theirs (HEAL 2.1, "The table's rows").
    pub(crate) fn machines_known(&mut self) {
        let d = self.drive.as_mut().expect(IN);
        for (n, m) in self.machines.rows().skip(wire::num::ix(d.servers())) {
            d.peer(n, m.peer);
        }
        if d.has_voters() {
            return;
        }
        let t = &self.machines;
        // A host's row, once made, stays: only a new one changes the list.
        if t.hosts_rows().count() != self.by_peer.len() {
            self.by_peer.clear();
            self.by_peer.extend(t.hosts_rows());
            self.by_peer.sort_by_key(|&n| t.get(n).map_or(0, |m| m.peer));
        }
        if let Some(voters) = t.hosts() {
            d.voters(voters);
        }
    }

    /// A frame came from machine `n`: a sign of life (`link-pings.2`).
    pub(crate) fn machine_frame(&mut self, n: u32) {
        self.machines.frame(n, self.now, &mut self.mfx);
    }

    /// The table's effects of the step: the links it closes, one of two
    /// to one machine, go `ended`; each member link down in the step, by a
    /// `LinkDown` or Node's own close, leaves its row; its changes wait
    /// for healing (HEAL 2.5).
    pub(crate) fn machines_out(&mut self, out: &mut crate::node::NodeOut) {
        for &link in &self.mfx.closed {
            self.links.close(link, crate::link::ENDED, out);
        }
        for (n, link) in self.links.dropped() {
            self.machines.down(n, link);
        }
        self.mfx.clear();
    }

    /// Health's machine rows (SHAPES 10.5, slice 2's draft): one for each
    /// row but this server's own, by number: its peer id, its link (0 for
    /// none), the milliseconds since it was last heard, gone, and the
    /// flags its last `PING` gave.
    pub(crate) fn machine_rows(&self, row: &mut Vec<u8>, mut put: impl FnMut(&mut Vec<u8>)) {
        let me = self.machines.me();
        for (_, m) in self.machines.rows().filter(|&(n, _)| n != me) {
            put_u64(row, m.peer);
            put_u32(row, m.link.unwrap_or(0));
            put_varint(row, self.now.saturating_sub(m.heard));
            row.push(u8::from(m.gone));
            row.push(m.says);
            put(row);
        }
    }

    /// The member link of server `n`, while one is up.
    pub(crate) fn link_of(&self, n: u32) -> Option<u32> {
        self.machines.get(n).and_then(|m| m.link)
    }

    /// The address of server `n`, as the table knows it.
    pub(crate) fn address_of(&self, n: u32) -> &str {
        self.machines.get(n).map_or("", |m| m.address.as_str())
    }

    /// The server number of peer id `peer`; none for 0 or one not known.
    pub(crate) fn number_of_peer(&self, peer: u64) -> Option<u32> {
        (peer != 0).then(|| self.machines.server(peer)).flatten()
    }

    /// The voters the stored config of a group's copy holds, by Raft id,
    /// the group's resource by its number: what a snapshot made from its
    /// log's storage would name. A view, for tests.
    #[must_use]
    pub fn stored_voters(&self, resource: u64, group: u16) -> Option<Vec<u64>> {
        let id = self.resources.get(&resource)?.id;
        self.drive.as_ref().expect(IN).stored_voters((id, group))
    }

    /// Each member link that is up, and its server's number, by number.
    pub(crate) fn member_links(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let me = self.machines.me();
        self.machines.rows().filter(move |&(n, _)| n != me).filter_map(|(n, m)| m.link.map(|l| (n, l)))
    }
}

/// The peer id of server `n` of table `t`; 0 for none.
pub(crate) fn peer_of(t: &Machines, n: Option<u32>) -> u64 {
    n.and_then(|n| t.get(n)).map_or(0, |m| m.peer)
}
