# What we found in Xous while making Atlas

Seen with xous-core 0.10.2, commit 31fbe23, in an emulator, never on a device. None of this has been reported to the Xous project yet. Each part says what we saw, what we read in the source, and what is a guess.

## 1. Time limits on the network don't work while it is quiet

**What we saw.** A program calls another over TCP with `set_read_timeout(20 s)`. The other end says nothing. The read doesn't come back after 20 seconds. It comes back when something else makes the network service look, such as a packet for another connection. On a quiet network it waits for ever. `connect_timeout` to a listener on the same device hung in the same way when it was called a second time, right after the first connection had broken off.

**In the source.** `services/net/src/main.rs`, the branch for `Opcode::NetPump` (line 1353):

```rust
if !iface.poll(timestamp, &mut device, &mut sockets) {
    // nothing to do, continue on.
    log::debug!("No change to socket readiness");
    continue;
}
```

`poll` says whether a socket changed. The code after it does more than hand over what came: it goes through everyone who waits (connect, receive, transmit, accept) and compares `expiry` with the clock. With `continue` nobody looks at `expiry` until a socket changes.

**To see it again.**

1. In hosted mode or on a device, let a small program listen, accept one connection, and then sleep.
2. In a second program: `let mut s = TcpStream::connect(..)?; s.set_read_timeout(Some(Duration::from_secs(5)))?; s.read(&mut [0; 1])`, and print the time before and after.
3. With no other traffic the second print doesn't come. We ran this with both programs on the loopback, in the emulator only. Hosted mode uses the same file, but we haven't tried it there.

**Our patch.** Take the `continue` out, so that the waiting ones are always looked at:

```diff
                 if !iface.poll(timestamp, &mut device, &mut sockets) {
-                    // nothing to do, continue on.
                     log::debug!("No change to socket readiness");
-                    continue;
                 } else {
```

With it, time limits came true, the second call went through or failed within its limit, and 20 MB came over in the emulator with several breaks. It costs a walk through the waiting lists at every pump. We didn't measure that, and we haven't run Xous's own tests with it.

**What is still a guess.**

- That a real device behaves the same. Other traffic on a real network (ARP, mDNS) may wake the service often enough to hide it.
- That the second call hangs for this reason alone. The patch cured it, but we didn't follow a single connection through smoltcp to see why.
- `connect_timeout(10 s)` also hands its 10 seconds to smoltcp's `set_timeout` (`std_tcpstream.rs`, line 60), and nothing takes it back after the connection stands. We saw connections die when they had been silent for longer than that while the app wrote to flash. We think that is why.

**What Atlas does meanwhile.** `src/far.rs`: the call has a thread of its own, a second one watches the clock, and after a minute of silence Atlas gives up on it and says so. The time to store something isn't spent inside a connection that must stay awake: if storage takes too long, Atlas hangs up and calls again where it was.

## 2. The storage stops for good when many pages are freed at once

**What we saw.** Deleting a map of 20 MB, 21 keys one after another, stopped the PDDB with a panic. Every program that used it afterwards waited until the next start.

**In the source.** `services/pddb/src/backend/hw.rs`, `fast_space_free` (line 1785): each freed page is written into a log of updates, which has room for 3,328 of them in the build we used. `fast_space_ensure_next_log` looks for the next free place and returns false when there is none. `fast_space_free` ignores that, and `self.fspace_log_next_addr.take().unwrap()` (line 1805) is the panic. The path that allocates pages makes room when the log is nearly full (`ensure_fast_space_alloc`). The path that frees them doesn't ask.

**To see it again.** Write 14 keys of 1 MB each, then delete them all in one go. 1 MB is about 260 pages.

**Around it.** Call `pddb.flush_space_update()` before deleting each large key (`src/disk.rs`, `drop_key`). With that 20 MB were deleted in a minute and a half.

**A guess.** That the right place to mend it is `fast_space_free` itself, or the server's handler for deleting keys. We changed nothing in the PDDB.

## 3. Writing a large key the usual way gets slower and slower

`PddbKey::write` puts the whole page table in order after every 4 KB. The first megabyte took 17 seconds, the fifth 41. The messages behind `std::fs`, 32 KB at a time with one sync at the end, took 29 seconds for each, the first or the last (`src/file.rs`). That is a cost, not a fault, but nothing in the documentation warns of it.
