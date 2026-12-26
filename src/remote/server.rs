// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! How to reach one server. There is no password in here.

use std::path::PathBuf;

use super::address::{self, Address, HOME};
use super::ssh_config;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Sftp,
    Ftp,
    /// FTP with TLS.
    Ftps,
    S3,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Sftp, Self::Ftp, Self::Ftps, Self::S3];

    pub fn scheme(self) -> &'static str {
        match self {
            Self::Sftp => "sftp",
            Self::Ftp => "ftp",
            Self::Ftps => "ftps",
            Self::S3 => "s3",
        }
    }

    /// The usual port.
    pub fn port(self) -> Option<u16> {
        match self {
            Self::Sftp => Some(22),
            Self::Ftp | Self::Ftps => Some(21),
            Self::S3 => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SignIn {
    /// The SSH agent first, then a password. For typed addresses.
    #[default]
    Any,
    Password,
    KeyFile(PathBuf),
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Server {
    pub kind: Kind,
    pub host: String,
    pub port: Option<u16>,
    /// For S3 the bucket.
    pub user: String,
    /// The folder to open first. Empty means the one the server opens by itself.
    pub folder: String,
    pub sign_in: SignIn,
    /// Only for S3, with `http://` or `https://`.
    pub endpoint: String,
    pub region: String,
    pub access_key: String,
    /// The bucket is part of the path and not of the host name.
    pub path_style: bool,
}

impl Server {
    /// The server of a typed address, with everything else as usual.
    pub fn of(address: &Address) -> Self {
        Self {
            kind: address.kind,
            host: address.host.clone(),
            port: address.port,
            user: address
                .user
                .clone()
                .unwrap_or_else(|| usual_user(address.kind, &address.host)),
            folder: address.path.clone(),
            ..Self::default()
        }
    }

    fn address(&self, path: String) -> Address {
        Address {
            kind: self.kind,
            user: Some(self.user.clone()).filter(|user| !user.is_empty()),
            host: self.host.to_lowercase(),
            port: self.port.filter(|&port| Some(port) != self.kind.port()),
            path,
        }
    }

    /// The part of its addresses that names the server. Passwords are kept under it.
    pub fn key(&self) -> String {
        self.address(String::new()).server()
    }

    /// The folder that opens first.
    pub fn start(&self) -> PathBuf {
        let folder = address::clean(&self.folder).filter(|folder| folder != "/");
        let folder = folder.unwrap_or_else(|| match self.kind {
            Kind::S3 => "/".into(),
            _ if self.folder.trim().is_empty() => HOME.into(),
            _ => "/".into(),
        });
        self.address(folder).full()
    }

    /// Whether others in the network can read everything, the password too.
    pub fn is_open_text(&self) -> bool {
        match self.kind {
            Kind::Ftp => true,
            Kind::S3 => self.endpoint.starts_with("http://"),
            Kind::Sftp | Kind::Ftps => false,
        }
    }
}

/// The user when none was named.
pub fn usual_user(kind: Kind, host: &str) -> String {
    match kind {
        Kind::Sftp => {
            let host = ssh_config::look_up(host);
            host.user.or_else(own_name).unwrap_or_default()
        }
        Kind::Ftp | Kind::Ftps => "anonymous".into(),
        Kind::S3 => String::new(),
    }
}

fn own_name() -> Option<String> {
    let name = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" });
    name.ok().filter(|name| !name.is_empty())
}
