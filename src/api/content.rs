use crate::{image::Image, prelude::*};

use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

/// Message content.
#[derive(From, Debug, Clone, Eq, PartialEq)]
#[from(Bytes, expr = Content::text(String::from_utf8_lossy(&value)))]
#[from(String, with = Content::text)]
#[from(&str, with = Content::text)]
#[from(Cow<'_, str>, with = Content::text)]
pub enum Content {
    #[from(skip)]
    Text {
        /// Message text.
        text: String,
    },

    #[from(skip)]
    Image {
        /// Image base64 url.
        image: Image,
        /// Image detail level (low/high/auto).
        detail: Option<String>,
    },
}

impl Content {
    /// Creates new text content.
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }

    /// Creates new image content from base64-url.
    pub fn image_url(base64_url: impl Into<String>, detail: Option<String>) -> Result<Self, Error> {
        Ok(Self::Image {
            image: Image::from_base64(base64_url)?,
            detail,
        })
    }

    /// Creates new image content from file.
    pub fn image_file(path: impl AsRef<Path>, detail: Option<String>) -> Result<Self, Error> {
        Ok(Self::Image {
            image: Image::from_file(path.as_ref())?,
            detail,
        })
    }

    /// Creates new image content from a remote `http(s)` url.
    pub fn image_remote(url: impl Into<String>, detail: Option<String>) -> Result<Self, Error> {
        Ok(Self::Image {
            image: Image::from_url(url)?,
            detail,
        })
    }

    /// Returns the text if this is a text content.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text { text } => Some(text.as_str()),
            _ => None,
        }
    }

    /// Returns true if text content is empty.
    pub fn is_empty(&self) -> bool {
        if let Self::Text { text } = self {
            text.is_empty()
        } else {
            false
        }
    }
}

impl TryFrom<&Path> for Content {
    type Error = Error;

    /// Reads an image file (never panics: a missing file is an `Err`).
    fn try_from(path: &Path) -> Result<Self, Error> {
        Content::image_file(path, None)
    }
}

impl TryFrom<PathBuf> for Content {
    type Error = Error;

    fn try_from(path: PathBuf) -> Result<Self, Error> {
        Content::image_file(path, None)
    }
}

/// Anything that can be turned into a list of message contents.
///
/// Lets `Messages::user("text")`, `Messages::user(vec![...])` and
/// `Messages::user(Content::text("..."))` all work.
pub trait IntoContents {
    fn into_contents(self) -> Vec<Content>;
}

impl IntoContents for Vec<Content> {
    fn into_contents(self) -> Vec<Content> {
        self
    }
}

impl<const N: usize> IntoContents for [Content; N] {
    fn into_contents(self) -> Vec<Content> {
        self.into_iter().collect()
    }
}

impl IntoContents for Content {
    fn into_contents(self) -> Vec<Content> {
        vec![self]
    }
}

impl IntoContents for String {
    fn into_contents(self) -> Vec<Content> {
        vec![Content::text(self)]
    }
}

impl IntoContents for &str {
    fn into_contents(self) -> Vec<Content> {
        vec![Content::text(self)]
    }
}

impl IntoContents for &String {
    fn into_contents(self) -> Vec<Content> {
        vec![Content::text(self.as_str())]
    }
}

impl ::serde::Serialize for Content {
    fn serialize<S>(&self, se: S) -> Result<S::Ok, S::Error>
    where
        S: ::serde::Serializer,
    {
        use serde::ser::SerializeStruct;

        match self {
            Content::Text { text } => {
                let mut s = se.serialize_struct("Content", 2)?;
                s.serialize_field("type", "text")?;
                s.serialize_field("text", text)?;
                s.end()
            }
            Content::Image { image, detail } => {
                let mut s = se.serialize_struct("Content", 2)?;
                s.serialize_field("type", "image_url")?;
                s.serialize_field("image_url", image)?;
                if let Some(detail) = detail {
                    s.serialize_field("detail", detail)?;
                }
                s.end()
            }
        }
    }
}

struct ContentVisitor;

impl<'de> serde::de::Visitor<'de> for ContentVisitor {
    type Value = Content;

    fn expecting(&self, formatter: &mut ::std::fmt::Formatter) -> ::std::fmt::Result {
        formatter.write_str("struct Content with type field")
    }

    fn visit_map<V>(self, mut map: V) -> Result<Self::Value, V::Error>
    where
        V: ::serde::de::MapAccess<'de>,
    {
        let mut ctype: Option<String> = None;
        let mut text: Option<String> = None;
        let mut image_url: Option<Image> = None;
        let mut detail: Option<String> = None;

        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "type" => {
                    if ctype.is_some() {
                        return Err(serde::de::Error::duplicate_field("type"));
                    }
                    ctype = Some(map.next_value()?);
                }
                "text" => {
                    if text.is_some() {
                        return Err(serde::de::Error::duplicate_field("text"));
                    }
                    text = Some(map.next_value()?);
                }
                "image_url" => {
                    if image_url.is_some() {
                        return Err(serde::de::Error::duplicate_field("image_url"));
                    }
                    image_url = Some(map.next_value()?);
                }
                "detail" => {
                    if detail.is_some() {
                        return Err(serde::de::Error::duplicate_field("detail"));
                    }
                    detail = Some(map.next_value()?);
                }
                _ => {
                    let _: serde::de::IgnoredAny = map.next_value()?;
                }
            }
        }

        let ctype = ctype.ok_or_else(|| serde::de::Error::missing_field("type"))?;

        match ctype.as_str() {
            "text" => {
                let text = text.ok_or_else(|| serde::de::Error::missing_field("text"))?;
                Ok(Content::Text { text })
            }
            "image_url" => {
                let image_url =
                    image_url.ok_or_else(|| serde::de::Error::missing_field("image_url"))?;
                Ok(Content::Image {
                    image: image_url,
                    detail,
                })
            }
            _ => Err(serde::de::Error::unknown_variant(
                &ctype,
                &["text", "image_url"],
            )),
        }
    }
}

impl<'de> serde::Deserialize<'de> for Content {
    fn deserialize<D>(de: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &["type", "text", "image_url", "detail"];
        de.deserialize_struct("Content", FIELDS, ContentVisitor)
    }
}
