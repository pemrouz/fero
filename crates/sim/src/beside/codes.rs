//! The plain model's refusal codes ([`super::shapes`]): a list of names with
//! their numbers, typed from SHAPES 11.7's table, sharing nothing with
//! `wire`'s.

/// SHAPES 11.7's refusal codes: each number with its name, row by row of
/// the page's table, 77 in all. 0 is not among them: it means done.
/// `tests/plain_shapes.rs` reads the page's table and holds this list to
/// it.
pub const CODES: [(u8, &str); 78] = [
    // 1 to 49: fix the call.
    (1, "invalid-key"),
    (2, "unencodable"),
    (3, "bad-key"),
    (4, "bad-path"),
    (5, "bad-shape"),
    (6, "bad-name"),
    (7, "bad-arg"),
    (8, "field-ttl"),
    (9, "bad-target"),
    (10, "bad-position"),
    (11, "too-large"),
    (12, "room-too-large"),
    (13, "cross-partition"),
    (14, "no-rows"),
    (15, "absent-row"),
    (16, "absent-path"),
    (17, "sparse-hole"),
    (18, "schema"),
    (19, "invalid"),
    (20, "methods-only"),
    (21, "forbidden"),
    (22, "no-such-method"),
    (23, "derived"),
    (24, "too-many-outputs"),
    (25, "stale-client"),
    (26, "no-undo"),
    // 50 to 69: an expected answer.
    (50, "conflict"),
    (51, "fenced"),
    (52, "rule"),
    (53, "rule-threw"),
    (54, "rule-timeout"),
    (55, "call-diverged"),
    (56, "threw"),
    (57, "locked"),
    (58, "limited"),
    (59, "no-answerer"),
    (60, "lapsed"),
    // 70 to 89: not now.
    (70, "read-only"),
    (71, "disk-full"),
    (72, "backpressure"),
    (73, "too-many-views"),
    (74, "too-many-keys"),
    (75, "busy"),
    // 90 to 99: it may have committed.
    (90, "timeout"),
    (91, "unknown"),
    (92, "closed"),
    (93, "restored"),
    // 100 to 119: a read threw, or a link ended.
    (100, "not-held"),
    (101, "not-ready"),
    (102, "ended"),
    (103, "aborted"),
    (104, "expired"),
    (105, "bad-cursor"),
    (106, "redeployed"),
    (107, "view-too-big"),
    (108, "scan-lost"),
    (109, "schema-changed"),
    // 120 to 139: at open, to an admin, or in health.
    (120, "config"),
    (121, "config-differs"),
    (122, "dir-held"),
    (123, "wrong-project"),
    (124, "wrong-cluster"),
    (125, "bucket-collision"),
    (126, "no-server-here"),
    (127, "unbound"),
    (128, "admin-only"),
    (129, "dir-condemned"),
    (130, "group-tainted"),
    (131, "dir-version"),
    (132, "journal-unreadable"),
    // 140 to 159: inside fero only.
    (140, "no-leader"),
    (141, "moved"),
    (142, "retry"),
    (143, "end"),
    (144, "gap"),
    (145, "stale-attempt"),
    (146, "empty"),
    (147, "dropped"),
];

/// The name SHAPES 11.7 gives a refusal code, if it names it.
#[must_use]
pub fn code_name(code: u8) -> Option<&'static str> {
    CODES.iter().find(|(number, _)| *number == code).map(|(_, name)| *name)
}
