<!--
SPDX-FileCopyrightText: 2026 Arne K.
SPDX-License-Identifier: CC-BY-NC-4.0
-->

# Send files with Wormhole

[Magic Wormhole](https://magic-wormhole.readthedocs.io) sends files from one device to another with a short code such as `7-guitarist-revenge`. usrfm speaks the same language as the `wormhole` command and as Wormhole apps for phones.

## Send

1. Select files or folders and press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>, or choose **Send with Wormhole** in the right-click menu.
2. Tell the other person the code, or let their phone scan the QR code.
3. Keep the window open until they have the file.

A folder, or several files, arrive as one archive. Each code works once.

## Receive

1. Press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd>.
2. Enter the code. The whole command `wormhole receive 7-guitarist-revenge` and the link from a QR code work too.
3. Look at the name and size, choose a folder, and press **Save**.

## Servers and privacy

The two devices need help to find each other. usrfm asks you once, before the first transfer, whether it may use the public servers of the Magic Wormhole project or should use yours.

| Server | What it does | Public one |
|---|---|---|
| Mailbox server | Brings the two devices together with the code | `relay.magic-wormhole.io` |
| Transit relay | Passes the data on when the devices cannot connect directly | `transit.magic-wormhole.io` |

The files are encrypted from one device to the other, so no server can read them. The servers and the other person see your IP address.

For your own servers, use the settings or the settings file:

```toml
[wormhole]
asked = true
mailbox = "ws://wormhole.example.org:4000/v1"
relay = "wormhole.example.org:4001"
```

Both devices need the same mailbox server. Mailbox addresses with `wss://` do not work yet. **Ask again** in **Settings > Files** shows the question at the next transfer.

You can switch Wormhole off in **Settings > Plugins**. usrfm itself then only connects to [servers](servers.md) that you add or type into the path bar.
