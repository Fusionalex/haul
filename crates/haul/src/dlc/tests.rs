use std::sync::Mutex;

use aes::cipher::BlockModeEncrypt;
use axum::extract::RawQuery;
use axum::routing::get;

use super::*;

const KEY: &[u8; 16] = b"0123456789abcdef";

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<dlc>
<header><generator><app>SkRvd25sb2FkZXI=</app></generator><dlcxmlversion>MjBfMDJfMjAwOA==</dlcxmlversion></header>
<content>
<package name="{one}" passwords="{pw}" comment="">
<file><url>{a}</url><filename>YS5yYXI=</filename><size>NDI=</size></file>
<file><url>{b}</url></file>
</package>
<package name="{none}"><file><url>{c}</url></file></package>
<package name="{one}"><file><url>{ftp}</url></file></package>
</content>
</dlc>"#;

fn xml() -> String {
    [
        ("{one}", "Größe & Co"),
        ("{pw}", r#"{"first", "sec,ond"}"#),
        ("{none}", "n.A."),
        ("{a}", "http://127.0.0.1:9/a.rar?x=1&y=2"),
        ("{b}", "http://127.0.0.1:9/b.rar"),
        ("{c}", "http://127.0.0.1:9/c.rar"),
        ("{ftp}", "ftp://example.org/d.rar"),
    ]
    .iter()
    .fold(XML.to_string(), |xml, (at, text)| {
        xml.replace(at, &B64.encode(text))
    })
}

fn encrypt(mut data: Vec<u8>, key: &[u8; 16], iv: &[u8; 16]) -> String {
    let len = data.len();
    let secret = cbc::Encryptor::<aes::Aes128>::new(key.into(), iv.into())
        .encrypt_padded::<NoPadding>(&mut data, len)
        .unwrap();
    B64.encode(secret)
}

fn tail() -> String {
    B64.encode([251; 64])
}

/// A `.dlc` file; `fill` pads the last block.
fn container(xml: &str, fill: impl Fn(&mut Vec<u8>)) -> String {
    let mut inner = B64.encode(xml).into_bytes();
    fill(&mut inner);
    format!("{}{}", encrypt(inner, KEY, KEY), tail())
}

fn zeros(data: &mut Vec<u8>) {
    data.resize(data.len().next_multiple_of(16), 0);
}

fn pkcs7(data: &mut Vec<u8>) {
    let n = 16 - data.len() % 16;
    data.resize(data.len() + n, n as u8);
}

/// The key service: keeps what it was asked and answers with `rc`.
async fn service(rc: String) -> (String, Arc<Mutex<Vec<String>>>) {
    let asked = Arc::new(Mutex::new(vec![]));
    let log = asked.clone();
    let answer = async move |RawQuery(query): RawQuery| {
        log.lock().unwrap().push(query.unwrap());
        format!("<rc>{rc}</rc>")
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/service.php", listener.local_addr().unwrap());
    let router = Router::new().route("/service.php", get(answer));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, asked)
}

fn request(container: String) -> AddContainer {
    AddContainer {
        container,
        file_name: Some("Holiday.DLC".into()),
        start: None,
        password: Some("mine".into()),
        proxy: None,
    }
}

#[tokio::test]
async fn a_container_becomes_packages() {
    let dir = tempfile::tempdir().unwrap();
    let app = crate::auth::tests::app_from(dir.path(), |_| {}).await;
    let (url, asked) = service(encrypt(KEY.to_vec(), PROGRAM_KEY, PROGRAM_IV)).await;
    let ids = add(&app.engine, request(container(&xml(), zeros)), &url)
        .await
        .unwrap();
    assert_eq!(ids.len(), 2);
    let stored: Vec<(String, String, bool)> =
        sqlx::query_as("SELECT name, passwords, collector FROM packages ORDER BY id")
            .fetch_all(&app.engine.db)
            .await
            .unwrap();
    assert_eq!(
        stored,
        [
            ("Größe & Co".into(), "mine\nfirst\nsec,ond".into(), true),
            ("Holiday".into(), "mine".into(), true)
        ]
    );
    let links: Vec<String> = sqlx::query_scalar("SELECT url FROM downloads ORDER BY id")
        .fetch_all(&app.engine.db)
        .await
        .unwrap();
    assert_eq!(
        links,
        [
            "http://127.0.0.1:9/a.rar?x=1&y=2",
            "http://127.0.0.1:9/b.rar",
            "http://127.0.0.1:9/c.rar"
        ]
    );
    // Only the key goes out, whole: its `+` and `/` survive the address.
    let query = asked.lock().unwrap().join("|");
    let sent: Vec<_> = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let expected = [
        ("srcType", "dlc".to_string()),
        ("destType", "pylo".into()),
        ("data", tail()),
    ];
    assert_eq!(sent, expected.map(|(k, v)| (k.to_string(), v)));
    app.engine.shutdown().await;
}

#[test]
fn every_padding_opens() {
    let both = |data: &mut Vec<u8>| {
        zeros(data);
        pkcs7(data);
    };
    let spaces = |data: &mut Vec<u8>| data.resize(data.len().next_multiple_of(16), b' ');
    let expected = packages(&xml()).unwrap();
    for file in [
        container(&xml(), zeros),
        container(&xml(), pkcs7),
        container(&xml(), both),
        container(&xml(), spaces),
        format!("\u{feff}{}\r\n", container(&xml(), zeros)),
    ] {
        let opened = Container::parse(&file).unwrap().open(KEY).unwrap();
        assert_eq!(opened, expected);
    }
}

#[test]
fn what_is_no_container_is_refused() {
    for text in [
        "",
        "abc",
        &"ä".repeat(200),
        &"A".repeat(88),
        &"A".repeat(98),
    ] {
        assert!(Container::parse(text).is_err(), "{text}");
    }
    let file = Container::parse(&container(&xml(), zeros)).unwrap();
    assert!(file.open(b"another key 1234").is_err());
    assert!(packages("<dlc><content/></dlc>").is_err());
}

#[tokio::test]
async fn the_service_says_no() {
    for (rc, key) in [
        (LIMIT_REACHED, "server_dlc_limit"),
        ("", "server_dlc_noKey"),
        ("AAAA", "server_dlc_noKey"),
    ] {
        let (url, _) = service(rc.into()).await;
        let error = fetch_key(&url, &tail()).await.unwrap_err();
        assert_eq!(crate::i18n::key(&error.to_string()).as_deref(), Some(key));
    }
    let status = async |status: StatusCode| {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let router = Router::new().fallback(async move || status);
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        url
    };
    for (url, key) in [
        // What it answers to a key it does not know.
        (
            status(StatusCode::INTERNAL_SERVER_ERROR).await,
            "server_dlc_noKey",
        ),
        (
            status(StatusCode::SERVICE_UNAVAILABLE).await,
            "server_dlc_serviceFailed",
        ),
        ("http://127.0.0.1:9/".into(), "server_dlc_serviceFailed"),
    ] {
        let error = fetch_key(&url, &tail()).await.unwrap_err();
        assert_eq!(crate::i18n::key(&error.to_string()).as_deref(), Some(key));
    }
}

#[test]
fn password_lists() {
    assert_eq!(passwords(""), [""; 0]);
    assert_eq!(passwords("a, b"), ["a, b"]);
    assert_eq!(passwords(r#"{ "a", "b" }"#), ["a", "b"]);
    assert_eq!(passwords("{x}"), ["{x}"]);
}

/// The first version of the format: plain text, passwords with each file.
#[test]
fn plain_text_stays_as_it_is() {
    let xml = r#"<dlc><header><generator><app>jDownloader</app><version>600</version></generator></header>
<content><package name="Test" passwords="YWJj"><file><url>http://a.org/a.rar</url><password>ZGVm</password></file>
<file><url>http://a.org/b.rar</url><password>ZGVm</password></file></package></content></dlc>"#;
    let expected = Package {
        name: Some("Test".into()),
        passwords: vec!["YWJj".into(), "ZGVm".into()],
        links: vec!["http://a.org/a.rar".into(), "http://a.org/b.rar".into()],
    };
    assert_eq!(packages(xml).unwrap(), [expected]);
}

/// Between that and today's version: base64, but passwords still with each file.
#[test]
fn encoded_passwords_of_files() {
    let xml = format!(
        "<dlc><content><package name=\"{}\"><file><url>{}</url><password>{}</password></file></package></content></dlc>",
        B64.encode("Test"),
        B64.encode("http://a.org/a.rar"),
        B64.encode(r#"{"abc","def"}"#)
    );
    assert_eq!(packages(&xml).unwrap()[0].passwords, ["abc", "def"]);
}
