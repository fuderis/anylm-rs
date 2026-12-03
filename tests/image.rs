use anylm::{Content, Error, Image};

const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

#[test]
fn from_base64_accepts_data_urls() {
    let img = Image::from_base64(format!("data:image/png;base64,{PNG_1X1}")).unwrap();
    let (mime, data) = img.parts().unwrap();

    assert_eq!(mime, "image/png");
    assert_eq!(data, PNG_1X1);
    assert!(!img.is_remote());
}

#[test]
fn from_base64_rejects_garbage() {
    assert!(matches!(Image::from_base64("no comma here"), Err(Error::InvalidBase64Url)));
    assert!(matches!(
        Image::from_base64("data:image/png;base64,@@@not-base64@@@"),
        Err(Error::InvalidBase64Url)
    ));
}

#[test]
fn remote_urls_are_supported_explicitly() {
    let img = Image::from_url("https://example.com/cat.png").unwrap();
    assert!(img.is_remote());
    assert!(img.parts().is_none());

    assert!(matches!(Image::from_url("ftp://example.com/cat.png"), Err(Error::UnsupportedImage(_))));
}

#[test]
fn from_file_detects_mime_and_reports_problems() {
    let dir = std::env::temp_dir();
    let png = dir.join(format!("anylm-test-{}.PNG", std::process::id()));
    std::fs::write(&png, [0x89, b'P', b'N', b'G']).unwrap();

    let img = Image::from_file(&png).unwrap();
    assert!(img.url.starts_with("data:image/png;base64,"));
    std::fs::remove_file(&png).ok();

    // unknown extension: a clear error instead of `application/octet-stream`
    assert!(matches!(Image::from_file(dir.join("file.xyz")), Err(Error::UnsupportedImage(_))));

    // missing file: an error instead of a panic
    assert!(matches!(
        Content::image_file(dir.join("anylm-missing.png"), None),
        Err(Error::Io(_))
    ));
    assert!(Content::try_from(dir.join("anylm-missing.png")).is_err());
}
