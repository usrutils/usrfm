<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Servers

usrfm opens folders on SFTP, FTP and S3 servers like folders on your computer. You can copy, move, rename and delete there, also between a server and your computer or between two servers.

<!-- picture: server | A folder on a server with four folders and seven files. The sidebar has the category Servers with three entries, and the status bar says SFTP, encrypted. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../assets/img/server-dark-1156.jxl 1156w, ../assets/img/server-dark-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/server-dark-1156.avif 1156w, ../assets/img/server-dark-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/server-dark-1156.webp 1156w, ../assets/img/server-dark-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/server-dark-1156.png" alt="A folder on a server with four folders and seven files. The sidebar has the category Servers with three entries, and the status bar says SFTP, encrypted." width="1156" height="756" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../assets/img/server-light-1156.jxl 1156w, ../assets/img/server-light-2312.jxl 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/server-light-1156.avif 1156w, ../assets/img/server-light-2312.avif 2312w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/server-light-1156.webp 1156w, ../assets/img/server-light-2312.webp 2312w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/server-light-1156.png" alt="A folder on a server with four folders and seven files. The sidebar has the category Servers with three entries, and the status bar says SFTP, encrypted." width="1156" height="756" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

## What does not work yet

- **Undo.** Changes on a server cannot be taken back. Only a copy from a server to your computer can.
- **Previews and thumbnails.** Files show their icon.
- **Properties.** Size and date are in the list.
- **Search in subfolders.** <kbd>Ctrl</kbd>+<kbd>F</kbd> filters the open folder.
- **Two-step sign-in.** A server that asks for a second code after the password or key lets you in with other programs only.
- **FTPS on port 990**, the older kind that is encrypted from the first byte. usrfm needs FTP that switches to TLS after connecting, usually on port 21.

The right-click menu leaves out what needs a file on your computer: archives, Wormhole, the terminal, and your own commands and scripts. Copy the files to your computer first.

usrfm does not notice when somebody else changes a folder on the server. Press <kbd>F5</kbd> to read it again.

## Add a server

Right click empty space in the sidebar and choose **New > Server…**, or use **Add server** in **Settings > Sidebar**. **Test connection** tries it before you save.

<!-- picture: part-server-form | The form Add a server for SFTP, with fields for the address, the user and the password, and the button Test connection. -->
<div class="shot"><picture class="only-dark"><source type="image/jxl" srcset="../assets/img/part-server-form-dark-552.jxl 552w, ../assets/img/part-server-form-dark-1104.jxl 1104w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/part-server-form-dark-552.avif 552w, ../assets/img/part-server-form-dark-1104.avif 1104w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/part-server-form-dark-552.webp 552w, ../assets/img/part-server-form-dark-1104.webp 1104w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/part-server-form-dark-552.png" alt="The form Add a server for SFTP, with fields for the address, the user and the password, and the button Test connection." width="552" height="524" decoding="async" loading="lazy"></picture><picture class="only-light"><source type="image/jxl" srcset="../assets/img/part-server-form-light-552.jxl 552w, ../assets/img/part-server-form-light-1104.jxl 1104w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/avif" srcset="../assets/img/part-server-form-light-552.avif 552w, ../assets/img/part-server-form-light-1104.avif 1104w" sizes="(min-width: 60em) 48rem, 95vw"><source type="image/webp" srcset="../assets/img/part-server-form-light-552.webp 552w, ../assets/img/part-server-form-light-1104.webp 1104w" sizes="(min-width: 60em) 48rem, 95vw"><img src="../assets/img/part-server-form-light-552.png" alt="The form Add a server for SFTP, with fields for the address, the user and the password, and the button Test connection." width="552" height="524" decoding="async" loading="lazy"></picture></div>
<!-- /picture -->

You can also type an SFTP or FTP address into the [path bar](search.md#the-path-bar), such as `sftp://mia@example.com/srv`. S3 storage has to be in the sidebar first.

| Kind | Address | Usual port |
|---|---|---|
| SFTP | `sftp://user@host:port/folder` | 22 |
| FTP with encryption | `ftps://user@host:port/folder` | 21 |
| FTP | `ftp://user@host:port/folder` | 21 |
| S3 | `s3://bucket@host/folder` | |

Without a folder, usrfm opens the one that the server chooses, usually your home folder there. A password never belongs in the address.

A dot in the sidebar shows whether you are connected. Right click the server to disconnect or edit it.

## Sign in

For SFTP, choose a password, a key file or the SSH agent. For an address that you typed, usrfm tries the agent first and then asks for a password. It reads `HostName`, `User`, `Port` and `IdentityFile` from `~/.ssh/config`, but only for hosts that are written there with their full name. It skips patterns, `Match` and `Include`.

usrfm asks for a password when it needs one, and can keep it in the password store of your system. It never writes one into a file. If your system has no such store, usrfm asks again after each start.

### Is it the right server?

The first time you connect with SFTP, usrfm shows the key of the server. Compare it with the one you got from whoever runs the server. usrfm reads `~/.ssh/known_hosts` but does not change it. Keys that you accept go into a file `known_hosts` next to `settings.toml`.

If the key of a server is another one later, usrfm does not connect. For FTP with encryption, the certificate has to be signed by somebody your system trusts.

### Is it encrypted?

The status bar says it for the open folder. SFTP always is. FTP is if you leave **Encrypt the connection** on. Without it, others in the network can read your password and your files, and usrfm says so in the form and when it asks for the password.

## Open and change files

usrfm copies the file to your computer and opens the copy. When you save it in the other program, usrfm asks whether to upload the new version. If somebody else has changed the file on the server in the meantime, usrfm asks which one to keep. The copies stay in the cache for 30 days.

A drag between your computer and a server copies, and the originals stay. To move files, use <kbd>Ctrl</kbd>+<kbd>X</kbd> and <kbd>Ctrl</kbd>+<kbd>V</kbd>. usrfm deletes an original only when its copy is complete. Between two servers, everything goes through your computer.

A server has no trash. usrfm counts what is in a folder and asks before it deletes it.

S3 storage cannot rename. usrfm copies the files there and deletes the old ones, so a new name for a large folder takes a while.

## The file in the sidebar

A server is an [entry in the sidebar](../customize/sidebar.md#an-entry) with a `url` in place of the `path`. This one signs in with a key:

```toml
name = "Home server"
url = "sftp://mia@example.com/srv"
sign-in = "key"
key-file = "~/.ssh/id_ed25519"
```

And this is a bucket in S3 storage:

```toml
name = "Backups"
url = "s3://backups@s3.eu-central-1.amazonaws.com"
region = "eu-central-1"
access-key = "AKIAIOSFODNN7EXAMPLE"
```

| Key | For | |
|---|---|---|
| `url` | All | Required |
| `sign-in` | SFTP | `password`, `key` or `agent`. Without it, usrfm tries the agent and then asks for a password |
| `key-file` | SFTP | Required when `sign-in` is `key` |
| `access-key` | S3 | Required. The secret key belongs in the password store, and usrfm asks for it |
| `endpoint` | S3 | Address of the storage. Default: `https://` and the host in the `url` |
| `region` | S3 | Default: `us-east-1` |
| `path-style` | S3 | `true` (default): the bucket is part of the path. `false`: part of the host name |

`name`, `icon` and `color` work as in every other entry.
