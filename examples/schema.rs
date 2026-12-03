#![cfg(feature = "derive")]

use anylm::{
    Completions, Messages, Schema,
    api::{IntoSchema, JsonSchema},
};
use serde::Deserialize;
use std::collections::HashMap;

/// Описание отдельного навыка
#[derive(Debug, Deserialize, Schema)]
pub struct Skill {
    /// Название навыка (например, "Rust", "Docker")
    pub name: String,

    /// Уровень владения в годах
    #[schema(min = 1, max = 30)]
    pub years_of_experience: u32,
}

/// Информация о контактах
#[derive(Debug, Deserialize, Schema)]
pub struct ContactInfo {
    /// Электронная почта
    pub email: String,

    /// Телефон (необязательное поле)
    pub phone: Option<String>,
}

/// Итоговая структурированная карточка разработчика
#[derive(Debug, Deserialize, Schema)]
pub struct DeveloperProfile {
    /// Полное имя
    pub full_name: String,

    /// Специализация
    #[schema(variants = ["Backend", "Frontend", "Fullstack", "DevOps"])]
    pub role: String,

    /// Контактные данные
    pub contact: ContactInfo,

    /// Список навыков
    pub skills: Vec<Skill>,

    /// Оценка инструментов от 1 до 10
    pub tool_ratings: HashMap<String, u8>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut messages = Messages::new().user(concat!(
        "Создай профиль для Senior Backend разработчика по имени Иван Иванов. ",
        "Он отлично знает Rust (6 лет) и Docker (4 года). ",
        "Контакты: ivan@example.com, телефон не указан. ",
        "Оцени его владение Git на 9 из 10, а Linux на 8 из 10."
    ));

    // Генерация структуры JsonSchema через метод трейта IntoSchema::schema()
    let schema: JsonSchema = DeveloperProfile::schema();
    dbg!(&schema);

    let response = Completions::openai()
        .base_url("https://routerai.ru/api")
        .read_key("ROUTERAI_API_KEY")?
        .model("qwen/qwen3-coder-next")
        .schema(schema)
        .complete(&mut messages)
        .await?;

    let profile: DeveloperProfile = serde_json::from_str(&response.text)?;
    println!("\nРезультат десериализации:");
    println!("{:#?}", profile);

    Ok(())
}
