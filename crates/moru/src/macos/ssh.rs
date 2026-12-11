//! SSH 접속 정보와 그로부터 만드는 명령. AppKit에 의존하지 않는 순수 로직입니다.
use std::path::Path;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Host {
    pub id: String,
    pub name: String,
    pub address: String,
    pub port: Option<u16>,
    pub user: String,
    pub key_path: String,
    /// 키체인에 비밀번호(키를 지정했으면 키 암호)가 저장되어 있는지.
    pub has_secret: bool,
    /// 마지막으로 접속을 시작한 시각(Unix 초). 0이면 접속한 적이 없습니다.
    pub last_used: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Invalid {
    Address,
    User,
    Port,
    Text,
}

impl Host {
    /// ssh 옵션으로 해석되거나 저장 형식을 깨뜨릴 값을 거절합니다.
    pub fn validate(&self) -> Result<(), Invalid> {
        let word = |text: &str| {
            !text.starts_with('-') && !text.chars().any(|c| c.is_whitespace() || c.is_control())
        };
        if self.address.is_empty() || !word(&self.address) || self.address.contains('@') {
            return Err(Invalid::Address);
        }
        if !word(&self.user) {
            return Err(Invalid::User);
        }
        if self.port == Some(0) {
            return Err(Invalid::Port);
        }
        if [&self.name, &self.key_path]
            .iter()
            .any(|text| text.chars().any(char::is_control))
        {
            return Err(Invalid::Text);
        }
        Ok(())
    }

    pub fn title(&self) -> &str {
        if self.name.is_empty() {
            &self.address
        } else {
            &self.name
        }
    }

    pub fn destination(&self) -> String {
        let mut text = String::new();
        if !self.user.is_empty() {
            text.push_str(&self.user);
            text.push('@');
        }
        text.push_str(&self.address);
        if let Some(port) = self.port {
            text.push_str(&format!(":{port}"));
        }
        text
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum SecretChange {
    Keep,
    Set,
    Delete,
}

/// 편집 결과로 키체인의 값을 어떻게 할지 정합니다. 인증 방식이 바뀌면 이전 값은 버려서,
/// 키 암호가 서버 비밀번호로(또는 그 반대로) 전송되지 않게 합니다.
pub(super) fn secret_change(
    existing: Option<&Host>,
    uses_key: bool,
    typed: bool,
    forget: bool,
) -> SecretChange {
    if typed {
        return SecretChange::Set;
    }
    match existing {
        Some(host) if host.has_secret && (forget || host.key_path.is_empty() == uses_key) => {
            SecretChange::Delete
        }
        _ => SecretChange::Keep,
    }
}

pub(super) fn parse_port(text: &str) -> Result<Option<u16>, Invalid> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse() {
        Ok(port) if port > 0 => Ok(Some(port)),
        _ => Err(Invalid::Port),
    }
}

/// 한 줄에 접속 정보 하나, 필드는 탭으로 나눕니다. `validate`가 탭과 줄바꿈을 막습니다.
pub(super) fn encode(hosts: &[Host]) -> String {
    hosts
        .iter()
        .map(|h| {
            [
                h.id.as_str(),
                &h.name,
                &h.address,
                &h.port.map(|p| p.to_string()).unwrap_or_default(),
                &h.user,
                &h.key_path,
                if h.has_secret { "1" } else { "0" },
                &h.last_used.to_string(),
            ]
            .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 손상된 줄은 건너뜁니다.
pub(super) fn decode(text: &str) -> Vec<Host> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            let [id, name, address, port, user, key_path, secret, last_used] = fields[..] else {
                return None;
            };
            let host = Host {
                id: id.to_owned(),
                name: name.to_owned(),
                address: address.to_owned(),
                port: parse_port(port).ok()?,
                user: user.to_owned(),
                key_path: key_path.to_owned(),
                has_secret: secret == "1",
                last_used: last_used.parse().ok()?,
            };
            (!host.id.is_empty() && host.validate().is_ok()).then_some(host)
        })
        .collect()
}

/// 검색어에 맞는 항목을 최근 접속 순으로, 접속한 적이 없으면 이름 순으로 돌려줍니다.
pub(super) fn search(hosts: &[Host], query: &str) -> Vec<Host> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<_> = hosts
        .iter()
        .filter(|h| {
            [h.title(), &h.destination()]
                .iter()
                .any(|text| text.to_lowercase().contains(&query))
        })
        .cloned()
        .collect();
    found.sort_by(|a, b| {
        b.last_used
            .cmp(&a.last_used)
            .then_with(|| a.title().to_lowercase().cmp(&b.title().to_lowercase()))
    });
    found
}

pub(super) fn expand_home(path: &str, home: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) => Path::new(home).join(rest).to_string_lossy().into_owned(),
        None => path.to_owned(),
    }
}

/// `ssh`에 넘길 인자. 목적지는 `--` 뒤에 두어 옵션으로 해석되지 않게 합니다.
pub(super) fn arguments(host: &Host, home: &str) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(port) = host.port {
        args.extend(["-p".to_owned(), port.to_string()]);
    }
    if !host.user.is_empty() {
        args.extend(["-l".to_owned(), host.user.clone()]);
    }
    if !host.key_path.is_empty() {
        args.extend([
            "-i".to_owned(),
            expand_home(&host.key_path, home),
            "-o".to_owned(),
            "IdentitiesOnly=yes".to_owned(),
        ]);
    }
    if host.has_secret {
        // 저장한 값이 틀렸을 때 같은 값을 반복해 보내지 않습니다.
        args.extend(["-o".to_owned(), "NumberOfPasswordPrompts=1".to_owned()]);
    }
    args.extend(["--".to_owned(), host.address.clone()]);
    args
}

pub(super) fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

pub(super) const ASKPASS_ID: &str = "MORU_ASKPASS_ID";
/// 설정되면 askpass는 저장한 값 말고는 아무것도 묻지 않고 실패합니다.
pub(super) const ASKPASS_BATCH: &str = "MORU_ASKPASS_BATCH";

/// 터미널의 ssh와 파일 목록이 함께 쓰는 연결 소켓. `%C`는 서버와 사용자마다 다릅니다.
/// 소켓 경로는 104바이트를 넘을 수 없어 짧은 `~/.ssh`에 둡니다.
pub(super) fn control_path(home: &str) -> String {
    format!("{}/.ssh/moru-%C", home.replace('%', "%%"))
}

/// 연결을 만들고 계속 유지하는 옵션. 끊긴 연결은 90초 안에 알아챕니다.
pub(super) fn shared_options(home: &str) -> Vec<String> {
    [
        "ControlMaster=auto".to_owned(),
        format!("ControlPath={}", control_path(home)),
        "ControlPersist=yes".to_owned(),
        "ServerAliveInterval=30".to_owned(),
        "ServerAliveCountMax=3".to_owned(),
    ]
    .into_iter()
    .flat_map(|option| ["-o".to_owned(), option])
    .collect()
}

/// 터미널에서 실행할 셸 스크립트. 비밀 값은 담지 않으며 실행하자마자 스스로를 지웁니다.
pub(super) fn script(host: &Host, home: &str, askpass: &str, failed: &str) -> String {
    let mut script = String::from("#!/bin/sh\nrm -f -- \"$0\"\nclear\n");
    if host.has_secret {
        script.push_str(&format!(
            "export SSH_ASKPASS={} SSH_ASKPASS_REQUIRE=force {ASKPASS_ID}={}\n",
            quote(askpass),
            quote(&host.id),
        ));
    }
    // 파일 목록이 다시 인증하지 않도록 이 연결을 공유합니다. 터미널을 닫아도 유지됩니다.
    script.push_str("mkdir -p -m 700 \"$HOME/.ssh\"\n");
    let args: Vec<_> = shared_options(home)
        .iter()
        .chain(&arguments(host, home))
        .map(|a| quote(a))
        .collect();
    script.push_str(&format!("/usr/bin/ssh {}\n", args.join(" ")));
    // 접속에 실패하면 오류를 읽을 수 있도록 창을 유지합니다. 255는 ssh 자체의 오류입니다.
    script.push_str(&format!(
        "status=$?\nif [ \"$status\" -eq 255 ]; then\n  printf '\\n%s ' {}\n  read -r _\nfi\nexit \"$status\"\n",
        quote(failed),
    ));
    script
}

/// ssh가 질문에 넣는 키 경로의 최대 바이트 수(`%.100s`).
const PROMPT_PATH_BYTES: usize = 100;

fn asks_for_key(prompt: &str, key: &str) -> bool {
    let Some(shown) = prompt
        .strip_prefix("Enter passphrase for key '")
        .and_then(|rest| rest.trim_end().strip_suffix("':"))
    else {
        return false;
    };
    if key.len() <= PROMPT_PATH_BYTES {
        return shown == key;
    }
    // 잘린 위치가 글자 중간이면 끝에 대체 문자가 남습니다.
    let shown = shown.trim_end_matches(char::REPLACEMENT_CHARACTER);
    shown.len() > PROMPT_PATH_BYTES - 4 && key.starts_with(shown)
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Prompt {
    /// 저장한 값으로 답합니다.
    Secret,
    /// 사용자가 터미널에 직접 입력합니다. `echo`는 입력을 화면에 보일지 여부입니다.
    Ask { echo: bool },
}

/// ssh가 askpass에 넘긴 질문을 분류합니다. `user`와 `address`는 `ssh -G`가 알려 준 값입니다.
/// 저장한 값은 이 서버의 비밀번호나 지정한 키의 암호를 묻는 질문에만 보냅니다.
pub(super) fn classify(prompt: &str, host: &Host, home: &str, user: &str, address: &str) -> Prompt {
    let lower = prompt.to_lowercase();
    let secret = if host.key_path.is_empty() {
        let target = format!("{user}@{address}").to_lowercase();
        lower.starts_with(&format!("{target}'s password:"))
            || lower
                .strip_prefix(&format!("({target}) "))
                .is_some_and(|rest| rest.trim() == "password:")
    } else {
        asks_for_key(prompt, &expand_home(&host.key_path, home))
    };
    if secret {
        Prompt::Secret
    } else {
        Prompt::Ask {
            echo: lower.contains("(yes/no"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> Host {
        Host {
            id: "1".into(),
            name: "웹 서버".into(),
            address: "example.com".into(),
            port: Some(2222),
            user: "deploy".into(),
            key_path: String::new(),
            has_secret: true,
            last_used: 0,
        }
    }

    #[test]
    fn survives_a_round_trip_and_skips_damaged_lines() {
        let hosts = vec![
            host(),
            Host {
                id: "2".into(),
                address: "10.0.0.1".into(),
                ..Host::default()
            },
        ];
        let text = format!("{}\nbroken\tline", encode(&hosts));
        assert_eq!(decode(&text), hosts);
        assert_eq!(decode(""), Vec::new());
    }

    #[test]
    fn rejects_values_that_would_become_options() {
        let with = |change: fn(&mut Host)| {
            let mut h = host();
            change(&mut h);
            h.validate()
        };
        assert_eq!(with(|_| {}), Ok(()));
        assert_eq!(
            with(|h| h.address = "-oProxyCommand=x".into()),
            Err(Invalid::Address)
        );
        assert_eq!(with(|h| h.address = "a b".into()), Err(Invalid::Address));
        assert_eq!(with(|h| h.address.clear()), Err(Invalid::Address));
        assert_eq!(with(|h| h.user = "-x".into()), Err(Invalid::User));
        assert_eq!(with(|h| h.name = "a\tb".into()), Err(Invalid::Text));
        assert_eq!(parse_port("0"), Err(Invalid::Port));
        assert_eq!(parse_port("70000"), Err(Invalid::Port));
        assert_eq!(parse_port(" "), Ok(None));
    }

    #[test]
    fn lists_recent_connections_first() {
        let named = |name: &str, last_used| Host {
            name: name.into(),
            last_used,
            ..host()
        };
        let hosts = [
            named("b", 0),
            named("old", 5),
            named("a", 0),
            named("new", 9),
        ];
        let names: Vec<_> = search(&hosts, "").into_iter().map(|h| h.name).collect();
        assert_eq!(names, ["new", "old", "a", "b"]);
        assert_eq!(search(&hosts, "OLD").len(), 1);
        assert_eq!(search(&hosts, "deploy@example").len(), 4);
    }

    #[test]
    fn quotes_every_value_in_the_script() {
        let mut h = host();
        h.key_path = "~/keys/it's mine".into();
        let text = script(&h, "/Users/me", "/Apps/Moru.app/moru", "실패");
        assert!(text.contains(r"'/Users/me/keys/it'\''s mine'"), "{text}");
        assert!(text.contains("'--' 'example.com'"), "{text}");
        assert!(text.contains("SSH_ASKPASS_REQUIRE=force"));
        assert!(
            text.contains("'ControlPath=/Users/me/.ssh/moru-%C'"),
            "{text}"
        );
        assert!(text.contains("'ControlPersist=yes'"), "{text}");
        h.has_secret = false;
        assert!(!script(&h, "/Users/me", "moru", "실패").contains("SSH_ASKPASS"));
    }

    #[test]
    fn answers_only_the_expected_question() {
        let h = host();
        let ask =
            |prompt: &str, h: &Host| classify(prompt, h, "/Users/me", "deploy", "Example.com");
        let hidden = Prompt::Ask { echo: false };
        assert_eq!(ask("deploy@example.com's password: ", &h), Prompt::Secret);
        assert_eq!(ask("(deploy@example.com) Password: ", &h), Prompt::Secret);
        assert_eq!(ask("deploy@jump.example.com's password: ", &h), hidden);
        assert_eq!(ask("(deploy@example.com) Verification code: ", &h), hidden);
        assert_eq!(
            ask(
                "Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
                &h
            ),
            Prompt::Ask { echo: true }
        );
        let keyed = Host {
            key_path: "~/.ssh/id".into(),
            ..host()
        };
        assert_eq!(
            ask("Enter passphrase for key '/Users/me/.ssh/id': ", &keyed),
            Prompt::Secret
        );
        assert_eq!(
            ask("Enter passphrase for key '/tmp/other': ", &keyed),
            hidden
        );
        assert_eq!(ask("deploy@example.com's password: ", &keyed), hidden);
    }

    #[test]
    fn recognizes_a_truncated_key_path() {
        // 100번째 바이트가 한글 한 글자의 중간에 걸립니다.
        let key = format!("/{}{}", "k".repeat(98), "키/id");
        let shown = String::from_utf8_lossy(&key.as_bytes()[..PROMPT_PATH_BYTES]);
        let prompt = format!("Enter passphrase for key '{shown}': ");
        assert!(asks_for_key(&prompt, &key));
        assert!(!asks_for_key("Enter passphrase for key '/k': ", &key));
        assert!(!asks_for_key(&prompt, &format!("/other{key}")));
    }

    #[test]
    fn drops_the_secret_when_the_sign_in_method_changes() {
        use SecretChange::*;
        let password = host();
        let keyed = Host {
            key_path: "~/.ssh/id".into(),
            ..host()
        };
        let change =
            |h: &Host, uses_key, typed, forget| secret_change(Some(h), uses_key, typed, forget);
        assert_eq!(change(&password, false, false, false), Keep);
        assert_eq!(change(&keyed, true, false, false), Keep);
        assert_eq!(change(&password, true, false, false), Delete);
        assert_eq!(change(&keyed, false, false, false), Delete);
        assert_eq!(change(&password, false, false, true), Delete);
        assert_eq!(change(&password, true, true, false), Set);
        assert_eq!(secret_change(None, false, false, false), Keep);
    }
}
