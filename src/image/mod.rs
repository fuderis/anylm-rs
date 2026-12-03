use crate::{prelude::*, utils};

use base64::{Engine as _, engine};

/// Image url: `data:<mime>;base64,<data>` or a remote `http(s)` url.
#[derive(Debug, Clone, Serialize, Deserialize, Eq, PartialEq)]
pub struct Image {
    pub url: String,
}

impl Image {
    /// Creates new base64 image from file path.
    pub fn from_file(file_path: impl AsRef<Path>) -> Result<Image, Error> {
        let file_path = file_path.as_ref();

        // detecting mime-type before reading the (possibly big) file:
        let ext = file_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());

        let mime_type = match ext.as_deref() {
            Some("png") => "image/png",
            Some("jpg") | Some("jpeg") => "image/jpeg",
            Some("gif") => "image/gif",
            Some("webp") => "image/webp",
            Some("bmp") => "image/bmp",
            other => {
                return Err(Error::UnsupportedImage(format!(
                    "unknown file extension {:?} of '{}' (supported: png, jpg, jpeg, gif, webp, bmp)",
                    other.unwrap_or(""),
                    file_path.display()
                )));
            }
        };

        let file_content = std::fs::read(file_path)?;
        let encoded = engine::general_purpose::STANDARD.encode(&file_content);
        let url = format!("data:{};base64,{}", mime_type, encoded);

        Ok(Image { url })
    }

    /// Creates new base64 image url (example: "data:image/png;base64,iVBORw0KGgoA...").
    pub fn from_base64(base64_url: impl Into<String>) -> Result<Image, Error> {
        let url = base64_url.into();

        let (_, data) = utils::parse_data_url(&url).ok_or(Error::InvalidBase64Url)?;
        if utils::validate_base64(data) {
            Ok(Image { url })
        } else {
            Err(Error::InvalidBase64Url)
        }
    }

    /// Creates new image from a remote `http(s)` url.
    pub fn from_url(url: impl Into<String>) -> Result<Image, Error> {
        let url = url.into();

        if utils::is_http_url(&url) {
            Ok(Image { url })
        } else {
            Err(Error::UnsupportedImage(format!(
                "'{url}' is not an http(s) url"
            )))
        }
    }

    /// Returns true if the image is a remote `http(s)` url.
    pub fn is_remote(&self) -> bool {
        utils::is_http_url(&self.url)
    }

    /// Returns `(mime_type, base64_data)` of a `data:` url.
    pub fn parts(&self) -> Option<(&str, &str)> {
        utils::parse_data_url(&self.url)
    }
}
