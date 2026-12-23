# My devices

On a fresh desktop FastDesk attempts to create a device set on first launch.
An existing installation keeps its v1 pairing until you choose **Add device → My devices → Enable sync**.
Pair your other devices again using the new invitation. Enabling this on an
existing computer changes its connection secret, clears the old local peer list
and clears stored unlock passwords. A self-hosted server must first enable the
directory. A failed create request leaves the local configuration unchanged.

## Everyday use

- Scan the invitation from any member, or paste its link. It lasts five minutes.
  Check the same eight-character code on an existing member before allowing
  the new device. Never approve a request you did not initiate.
- Members ask by themselves. A desktop shows the request in the middle of the
  FastDesk window. When that window is hidden or behind others it sends a system
  notification, or opens the window if notifications are off. Requests are
  checked every six seconds. **Later** hides one until FastDesk restarts. It
  stays listed under My devices.
- A phone asks while FastDesk is open on the device list. It cannot notify in
  the background, because the service has no push channel.
- Every member can invite another device, change a shared display name, group
  or favorite, or remove any other member. A device cannot remove itself.
  The first device has the same permissions as all the others.
- Only computers can accept remote desktop sessions. Incoming connections,
  local allowlists, passwords, display choices and system permissions are local.
  A phone appears in the membership list. An offline computer stays visible.
- On any device you can generate a recovery key. Save it privately offline.
  Generating a new key or removing a device invalidates the previous key.
  A restore replaces all members with the restoring device and consumes the key.
  If every device and the recovery key are lost, pair again from scratch.
- Choose **Temporary share** on a computer to share control of its physical
  screen. Anyone holding that link can control the computer once. It must be
  opened within five minutes. Disconnect, stop sharing, or wait up to one
  hour to end access. A new link cancels the previous one. This uses the
  native Core transport. Clipboard sync, saved unlock passwords, session
  migration and legacy fallback are disabled for guests. A guest can still
  interact with anything accessible on the shared desktop.

## Storage and availability

The discovery server stores a signed history including device public keys,
encrypted names and settings sealed separately to admitted devices. It sees
membership and request timing. Pending requests expire in memory. Desktop
clients keep a signed cache under the FastDesk configuration directory and
their normal local workspace file. Mobile clients keep credentials in the
iOS Keychain or encrypted with an Android Keystore key.

A host accepts managed connections only with a verified roster refreshed in
the past 90 seconds. Removal takes effect on the next successful refresh. The
host refreshes every 20 seconds, and every 3 seconds after a failure. Without a
fresh roster it makes a device with the workspace key wait up to 5 seconds for
one, then closes with code 8, which tells the client that a retry may work.
A stale host stops accepting managed connections and closes existing ones.
Changes require the directory service. Removing a member cannot erase data
it has already read, rotate the discovery secret on every device or revoke
access to older computers that still accept v1 connections. Previously paired
legacy hosts must also be migrated. Signed history rejects a rollback behind
the local checkpoint. A server withholding newer entries can still delay
revocation. Use HTTPS on self-hosted installations and protect service tokens.

## Operating a server

Set the optional TOML field below in a private writable directory and restart
the discovery service. Keep the file across deployments. Omit the field to
disable the v2 API while continuing to serve v1 clients.

    device_group_ledger_path = "/var/lib/fastdesk/device-groups.json"

Use one writer, protect the ledger and its backups, and keep the path separate
from the usage ledger. For small deployments the store accepts up to 128 sets,
128 members per set and 8 MiB total. A full store rejects writes. It never
silently prunes revocations. The public service should be monitored for
capacity. Prefer invite-restricted discovery for private installations.

For an isolated test, run a second instance listening only on loopback with
a separate ledger. Run the service test named
`equal_members_invite_edit_and_revoke_over_http` with
`FD_LOOPBACK_TEST_PORT` set to its local discovery port. By default the test
creates its own temporary instance.
