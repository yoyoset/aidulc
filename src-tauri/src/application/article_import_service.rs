//! application/article_import_service.rs —— 随手精读: 英文短文 → 标准单章 bookpack (v43)
//!
//! 契约: docs/02 §4 / §5.3 B1, docs/04 §3.2 通道 D。
//!
//! 设计前提 (必须守住): 短文**不另建第二套阅读页**, 而是生成与整本书同构的单章
//! bookpack, 复用书库/三模式播放器/词库统计。因此这里只做"文本 → 章节目录 + 句子"
//! 的确定性转换, 不调 LLM, 不合成音频:
//! - 无音频时 `audio_seconds = 0`, 客户端负责降级浏览器 Web Speech TTS (B1);
//! - 分句与分词是纯函数, 便于测试; 词性留空, lemma 统一小写。
//!
//! 已知边界: 这里的分句只按终止标点切, 不处理缩写 (e.g. "Mr.") —— 短文场景可接受,
//! 且错误的句子边界只影响断句观感, 不影响可读性。整本长书仍走 prep 侧车。

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// 分句: 终止标点 (. ! ?) 后接空白或结尾时切分, 保留标点。
pub fn split_sentences(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = normalized.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?') {
            let next = chars.get(i + 1).copied();
            let boundary = next.map(|n| n.is_whitespace() || n == '\n').unwrap_or(true);
            if boundary {
                push_sentence(&mut out, &cur);
                cur.clear();
            }
        } else if c == '\n' {
            // 换行有两种: 段落空行 (一定切) 与排版软换行 (不应把一句话切成两半)。
            // 判据取"下一行是否以大写/数字/引号开头" —— 新标题或新句子才切;
            // 小写开头的下一行几乎一定是同一句的折行 (粘贴 PDF 文章时很常见)。
            if cur.trim().is_empty() || next_is_blank(&chars, i) || next_starts_sentence(&chars, i)
            {
                push_sentence(&mut out, &cur);
                cur.clear();
            } else {
                cur.pop(); // 去掉换行本身, 折行用空格续上 (push_sentence 会归一空白)
                cur.push(' ');
            }
        }
    }
    push_sentence(&mut out, &cur);
    out
}

fn next_is_blank(chars: &[char], i: usize) -> bool {
    chars.get(i + 1).map(|c| c.is_whitespace()).unwrap_or(true)
}

/// 下一行是否像"新的一句/新标题": 跳过行首空白后, 首字符是大写字母、数字或引号。
fn next_starts_sentence(chars: &[char], i: usize) -> bool {
    let mut j = i + 1;
    while let Some(&c) = chars.get(j) {
        if c == '\n' {
            return true;
        }
        if !c.is_whitespace() {
            return c.is_uppercase() || c.is_numeric() || matches!(c, '"' | '\'' | '“' | '‘');
        }
        j += 1;
    }
    true
}

fn push_sentence(out: &mut Vec<String>, raw: &str) {
    let s = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if !s.is_empty() {
        out.push(s);
    }
}

/// 分词: [单词, 词性(""), lemma]。标点独立成段, 与阅读器 segments 物理序一致。
pub fn segment(sentence: &str) -> Vec<[String; 3]> {
    let mut out = Vec::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut Vec<[String; 3]>| {
        if word.is_empty() {
            return;
        }
        let lower = word.to_lowercase();
        out.push([word.clone(), String::new(), lower]);
        word.clear();
    };
    for c in sentence.chars() {
        if c.is_alphanumeric() || c == '\'' || c == '-' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            if !c.is_whitespace() {
                let s = c.to_string();
                out.push([s.clone(), String::new(), s]);
            }
        }
    }
    flush(&mut word, &mut out);
    out
}

pub struct ArticleInput<'a> {
    pub title: &'a str,
    pub raw_text: &'a str,
    pub source_language: &'a str,
    pub target_language: &'a str,
    pub tags: Vec<String>,
    /// 可选: 逐句译文, 下标与分句结果对应。缺省时 translation 为空。
    pub translations: Vec<String>,
}

/// 生成 bookpack.json 的 Value (不落盘, 便于单测)。
pub fn build_bookpack(input: &ArticleInput<'_>, now_ms: i64) -> Result<Value, String> {
    let sentences = split_sentences(input.raw_text);
    if sentences.is_empty() {
        return Err("正文为空, 没有可导入的句子".into());
    }
    let mut rows = Vec::with_capacity(sentences.len());
    for (i, s) in sentences.iter().enumerate() {
        let segs = segment(s);
        let seg_json: Vec<Value> = segs.iter().map(|v| json!([v[0], v[1], v[2]])).collect();
        let translation = input.translations.get(i).cloned().unwrap_or_default();
        rows.push(json!({
            "original_text": s,
            "translation": translation,
            "explanation": "",
            "segments": seg_json,
            "phrasal_verbs": [],
            "audio": null,
            "words": [],
            "status": "ok",
            "failedStages": [],
        }));
    }
    let mut tags = input.tags.clone();
    if !tags.iter().any(|t| t == "短文") {
        tags.push("短文".into());
    }
    Ok(json!({
        "schemaVersion": 1,
        "title": input.title,
        "author": "",
        "sourceLanguage": input.source_language,
        "targetLanguage": input.target_language,
        "tags": tags,
        "profile": { "id": "shortread", "name": "随手精读", "explainStrategy": "brief" },
        "generatedAt": now_ms,
        "prepVersion": "quick-import-2.1",
        "cover": null,
        "chapters": [{
            "index": 0,
            "title": input.title,
            "audioFile": "",
            "images": [],
            "sentences": rows,
        }],
        "quality": {
            "stages": {},
            "summary": format!("随手精读短文 · {} 句 · 无预合成音频 (由浏览器 TTS 朗读)", sentences.len()),
            "failedSentences": [],
            "notices": [],
            "noticeCounts": {},
        },
    }))
}

/// 写入书包目录: bookpack.json + 空 audio/ 目录。
/// `pack_dir` 由调用方给出 (服务端 book_root 下的稳定路径), 这里不决定位置。
pub fn write_bookpack(pack_dir: &Path, bookpack: &Value) -> Result<PathBuf, String> {
    std::fs::create_dir_all(pack_dir).map_err(|e| format!("建书包目录失败: {e}"))?;
    std::fs::create_dir_all(pack_dir.join("audio")).map_err(|e| format!("建音频目录失败: {e}"))?;
    let text =
        serde_json::to_string_pretty(bookpack).map_err(|e| format!("序列化书包失败: {e}"))?;
    let file = pack_dir.join("bookpack.json");
    std::fs::write(&file, text).map_err(|e| format!("写 bookpack.json 失败: {e}"))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_on_terminators_and_paragraph_breaks() {
        let s = split_sentences("Hello world. How are you?\n\nA title\nNew line here!");
        assert_eq!(
            s,
            vec!["Hello world.", "How are you?", "A title", "New line here!"]
        );
    }

    #[test]
    fn segment_keeps_punctuation_and_lowercases_lemma() {
        let segs = segment("It's a well-known fact, really.");
        let words: Vec<&str> = segs.iter().map(|v| v[0].as_str()).collect();
        assert_eq!(
            words,
            vec!["It's", "a", "well-known", "fact", ",", "really", "."]
        );
        assert_eq!(segs[0][2], "it's");
        assert_eq!(segs[2][2], "well-known");
    }

    #[test]
    fn bookpack_is_single_chapter_and_audio_free() {
        let input = ArticleInput {
            title: "A Short Read",
            raw_text: "First sentence. Second one!",
            source_language: "en",
            target_language: "zh-CN",
            tags: vec![],
            translations: vec!["第一句。".into()],
        };
        let bp = build_bookpack(&input, 1_000).unwrap();
        assert_eq!(bp["schemaVersion"], 1);
        assert_eq!(bp["chapters"].as_array().unwrap().len(), 1);
        let ch = &bp["chapters"][0];
        assert_eq!(ch["audioFile"], "");
        assert_eq!(ch["sentences"].as_array().unwrap().len(), 2);
        assert_eq!(ch["sentences"][0]["translation"], "第一句。");
        assert!(bp["tags"].as_array().unwrap().iter().any(|t| t == "短文"));
    }

    #[test]
    fn empty_text_is_rejected() {
        let input = ArticleInput {
            title: "x",
            raw_text: "   \n\n ",
            source_language: "en",
            target_language: "zh-CN",
            tags: vec![],
            translations: vec![],
        };
        assert!(build_bookpack(&input, 1).is_err());
    }
}
