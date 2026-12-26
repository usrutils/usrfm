// SPDX-FileCopyrightText: 2026 Arne K.
// SPDX-License-Identifier: EUPL-1.2

//! How a server is written into the file of its entry in the sidebar. `sidebar_files` has the
//! rest of the file. A password never gets into it.

use serde::Deserialize;
use toml_edit::{DocumentMut, Value};

use crate::menu_files::{remove_key, set};
use crate::remote::{Kind, Server, SignIn, address, ssh_config};

pub const HEADER: &str = "# A server in the sidebar of usrfm. Its password is not in here, it is in the password store of\n# the system.\n";

/// The parts of the file that only servers have.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Fields {
    /// `password`, `key` or `agent`.
    pub sign_in: Option<String>,
    pub key_file: Option<String>,
    pub endpoint: Option<String>,
    pub region: Option<String>,
    pub access_key: Option<String>,
    pub path_style: Option<bool>,
}

impl Fields {
    pub fn is_empty(&self) -> bool {
        let texts = [
            &self.sign_in,
            &self.key_file,
            &self.endpoint,
            &self.region,
            &self.access_key,
        ];
        texts.iter().all(|text| text.is_none()) && self.path_style.is_none()
    }
}

pub fn read(url: &str, fields: Fields) -> Result<Server, String> {
    let Some(address) = address::parse(url) else {
        return Err(format!(
            "“{}” is not an address like sftp://user@host",
            url.split('@').next_back().unwrap_or_default()
        ));
    };
    let address = address?;
    let is_home =
        address.path == "/" && !url.trim_end().ends_with('/') || address.path == address::HOME;
    let mut server = Server::of(&address);
    if is_home {
        server.folder = String::new();
    }
    if address.kind == Kind::S3 {
        if server.user.is_empty() {
            return Err("the address has no bucket, like s3://bucket@host".into());
        }
        let host = address.server();
        let host = host.rsplit('@').next().unwrap_or_default();
        server.endpoint = fields.endpoint.unwrap_or_else(|| format!("https://{host}"));
        if !server.endpoint.starts_with("https://") && !server.endpoint.starts_with("http://") {
            return Err("the “endpoint” has to start with https://".into());
        }
        server.region = fields.region.unwrap_or_else(|| "us-east-1".into());
        server.access_key = fields.access_key.ok_or("has no “access-key”")?;
        server.path_style = fields.path_style.unwrap_or(true);
        return Ok(server);
    }
    server.sign_in = match (fields.sign_in.as_deref(), fields.key_file) {
        (None, None) => SignIn::Any,
        (Some("password"), _) => SignIn::Password,
        (Some("agent"), _) => SignIn::Agent,
        (Some("key") | None, Some(path)) => SignIn::KeyFile(ssh_config::expand(&path)),
        (Some("key"), None) => return Err("has no “key-file”".into()),
        (Some(other), _) => return Err(format!("unknown way to sign in “{other}”")),
    };
    Ok(server)
}

/// Writes only what differs from `old`, so comments stay.
pub fn write(document: &mut DocumentMut, old: Option<&Server>, new: &Server) {
    let parts = |server: &Server| -> [(&'static str, Option<Value>); 7] {
        let is_s3 = server.kind == Kind::S3;
        let text = |text: &str| is_s3.then(|| Value::from(text));
        let sign_in = match &server.sign_in {
            SignIn::Any => None,
            SignIn::Password => Some("password"),
            SignIn::KeyFile(_) => Some("key"),
            SignIn::Agent => Some("agent"),
        };
        let key_file = match &server.sign_in {
            SignIn::KeyFile(path) => Some(short(path)),
            _ => None,
        };
        [
            ("url", Some(url(server).into())),
            ("sign-in", sign_in.filter(|_| !is_s3).map(Value::from)),
            ("key-file", key_file.map(Value::from)),
            ("endpoint", text(&server.endpoint)),
            ("region", text(&server.region)),
            ("access-key", text(&server.access_key)),
            ("path-style", is_s3.then(|| server.path_style.into())),
        ]
    };
    let same = |a: &Option<Value>, b: &Option<Value>| {
        a.as_ref().map(Value::to_string) == b.as_ref().map(Value::to_string)
    };
    let before = old.map(parts);
    for (ix, (key, value)) in parts(new).into_iter().enumerate() {
        if before
            .as_ref()
            .is_some_and(|before| same(&before[ix].1, &value))
        {
            continue;
        }
        match value {
            Some(value) => set(document.as_table_mut(), key, value),
            None => remove_key(document, key),
        }
    }
}

pub fn short(path: &std::path::Path) -> String {
    let home = ssh_config::home();
    let short = crate::sidebar_files::short_path(path, home.as_deref());
    short.unwrap_or_else(|_| path.display().to_string())
}

/// The address with the folder that opens first, if there is one.
pub fn url(server: &Server) -> String {
    let folder = server.folder.trim();
    let folder = address::clean(folder).filter(|_| !folder.is_empty());
    format!("{}{}", server.key(), folder.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(server: &Server) -> String {
        let mut document = DocumentMut::new();
        write(&mut document, None, server);
        let text = document.to_string();
        let mut table: toml_edit::DocumentMut = text.parse().unwrap();
        let url = table.remove("url").unwrap();
        let fields = toml_edit::de::from_document(table).unwrap();
        assert_eq!(read(url.as_str().unwrap(), fields).as_ref(), Ok(server));
        text
    }

    #[test]
    fn servers_are_the_same_after_writing() {
        let sftp = Server {
            host: "host".into(),
            port: Some(2222),
            user: "me".into(),
            folder: "/a b/ä".into(),
            sign_in: SignIn::Password,
            ..Server::default()
        };
        round(&sftp);
        round(&Server {
            folder: String::new(),
            sign_in: SignIn::KeyFile("/keys/one".into()),
            ..sftp.clone()
        });
        round(&Server {
            folder: "/".into(),
            sign_in: SignIn::Agent,
            ..sftp.clone()
        });
        let s3 = Server {
            kind: Kind::S3,
            host: "s3.example.org".into(),
            user: "bucket".into(),
            endpoint: "https://s3.example.org".into(),
            region: "eu".into(),
            access_key: "key".into(),
            path_style: false,
            ..Server::default()
        };
        assert!(round(&s3).contains("url = \"s3://bucket@s3.example.org\""));
    }

    #[test]
    fn keeps_comments_and_removes_what_is_gone() {
        let text = "url = \"sftp://me@host\" # mine\nsign-in = \"key\"\nkey-file = \"/a\"\n";
        let mut document: DocumentMut = text.parse().unwrap();
        let old = Server {
            host: "host".into(),
            user: "me".into(),
            sign_in: SignIn::KeyFile("/a".into()),
            ..Server::default()
        };
        let mut new = old.clone();
        new.sign_in = SignIn::Agent;
        write(&mut document, Some(&old), &new);
        assert_eq!(
            document.to_string(),
            "url = \"sftp://me@host\" # mine\nsign-in = \"agent\"\n"
        );
    }

    #[test]
    fn says_what_is_wrong_without_the_password() {
        for url in [
            "sftp://me:hunter2@host",
            "nope://me:hunter2@host",
            "s3://host",
        ] {
            let error = read(url, Fields::default()).unwrap_err();
            assert!(!error.contains("hunter2"), "{error}");
        }
    }
}
