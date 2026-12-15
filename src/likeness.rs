//! Finds series whose names mean the same although no rule joins them, such as Asterix and
//! Asteriks: EmbeddingGemma 2 turns each name into a vector, and those of one series lie close.
//! Only series with a single comic are compared. What was worked out is kept on disk.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// Numbers in a vector.
const WIDTH: usize = 768;
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
const PREFIX: &str = "task: sentence similarity | query: ";
/// How near two names have to be. In the names this was tried with, everything below also had
/// different series in it.
const NEAR: f32 = 0.95;
/// The same if one name is the other with more words: mostly that is a series of its own, like
/// Justice League Dark.
const NEAR_WITH_MORE: f32 = 0.965;
/// Vectors on disk, so that the file does not grow for ever.
const MOST_KEPT: usize = 20_000;
const HEADER: &[u8] = b"PTVEC1\n";

pub struct Series {
    pub key: String,
    pub name: String,
    pub comics: usize,
}

type Vectors = BTreeMap<String, Vec<i8>>;

/// Which series belong to which other one, by their keys.
pub fn find(all: &[Series], store: &Path) -> Result<Vec<(String, String)>, String> {
    let mut vectors = read(store);
    let missing: Vec<&str> = all
        .iter()
        .map(|s| s.name.as_str())
        .filter(|name| !vectors.contains_key(*name))
        .collect();
    if !missing.is_empty() {
        work_out(&missing, &mut vectors)?;
        write(store, &vectors, all);
    }
    Ok(matches(all, &vectors))
}

fn matches(all: &[Series], vectors: &Vectors) -> Vec<(String, String)> {
    let nearest = |one: &Series| {
        let here = vectors.get(&one.name)?;
        let near = all.iter().filter(|other| other.key != one.key);
        let near = near.filter_map(|other| {
            let limit = limit(&one.name, &other.name)?;
            let likeness = likeness(here, vectors.get(&other.name)?);
            (likeness >= limit).then_some((likeness, other))
        });
        near.max_by(|a, b| a.0.total_cmp(&b.0))
    };
    let alone = all.iter().filter(|series| series.comics == 1);
    alone
        .filter_map(|one| Some((one.key.clone(), nearest(one)?.1.key.clone())))
        .collect()
}

/// How near the names have to be, or `None` if they are never the same: with different numbers,
/// or as initials, which say too little.
fn limit(one: &str, other: &str) -> Option<f32> {
    let digits = |name: &str| -> String { name.chars().filter(char::is_ascii_digit).collect() };
    let letters = |name: &str| name.chars().filter(|c| c.is_alphanumeric()).count();
    if digits(one) != digits(other) || letters(one) < 4 || letters(other) < 4 {
        return None;
    }
    let (one, other) = (
        crate::series::telling_words(one),
        crate::series::telling_words(other),
    );
    let within = |a: &[String], b: &[String]| a.iter().all(|word| b.contains(word));
    let more = within(&one, &other) || within(&other, &one);
    Some(if more { NEAR_WITH_MORE } else { NEAR })
}

fn likeness(a: &[i8], b: &[i8]) -> f32 {
    let dot = |a: &[i8], b: &[i8]| -> i32 {
        let pairs = a.iter().zip(b);
        pairs.map(|(a, b)| i32::from(*a) * i32::from(*b)).sum()
    };
    let lengths = (dot(a, a) as f32 * dot(b, b) as f32).sqrt();
    dot(a, b) as f32 / lengths.max(1.0)
}

/// In steps of 1/127 of the largest number.
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
fn smaller(vector: &[f32]) -> Vec<i8> {
    let largest = vector.iter().fold(f32::EPSILON, |m, v| m.max(v.abs()));
    let step = |v: &f32| (v / largest * 127.0).round() as i8;
    vector.iter().map(step).collect()
}

fn read(store: &Path) -> Vectors {
    let data = std::fs::read(store).unwrap_or_default();
    let mut vectors = Vectors::new();
    let Some(mut rest) = data.strip_prefix(HEADER) else {
        return vectors;
    };
    while let Some((length, after)) = rest.split_first_chunk::<2>() {
        let length = usize::from(u16::from_le_bytes(*length));
        let Some((name, after)) = after.split_at_checked(length) else {
            break;
        };
        let Some((vector, after)) = after.split_at_checked(WIDTH) else {
            break;
        };
        if let Ok(name) = std::str::from_utf8(name) {
            let vector = vector.iter().map(|b| b.cast_signed()).collect();
            vectors.insert(name.to_owned(), vector);
        }
        rest = after;
    }
    vectors
}

/// Keeps the names of other folders too, until there are too many.
fn write(store: &Path, vectors: &Vectors, used: &[Series]) {
    let full = vectors.len() > MOST_KEPT;
    let used: HashMap<&str, ()> = used.iter().map(|s| (s.name.as_str(), ())).collect();
    let mut data = HEADER.to_vec();
    for (name, vector) in vectors {
        let Ok(length) = u16::try_from(name.len()) else {
            continue;
        };
        if full && !used.contains_key(name.as_str()) {
            continue;
        }
        data.extend(length.to_le_bytes());
        data.extend(name.as_bytes());
        data.extend(vector.iter().map(|v| v.cast_unsigned()));
    }
    let _ = store.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(store, data);
}

#[cfg(not(feature = "onnx"))]
fn work_out(_: &[&str], _: &mut Vectors) -> Result<(), String> {
    Err("This build has no support for ONNX models".into())
}

#[cfg(feature = "onnx")]
fn work_out(names: &[&str], vectors: &mut Vectors) -> Result<(), String> {
    use ort::session::Session;
    use ort::value::{DynValue, Tensor};

    let [model, _, tokenizer] = crate::models::SERIES_NAMES;
    let failed = |e: ort::Error| format!("The model for names failed: {e}");
    let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 8));
    let builder = Session::builder().map_err(failed)?;
    let mut session = builder
        .with_intra_threads(threads)
        .map_err(|e| format!("The model for names failed: {e}"))?
        .commit_from_file(model.path())
        .map_err(failed)?;
    let tokenizer = tokenizers::Tokenizer::from_file(tokenizer.path())
        .map_err(|e| format!("Cannot load the tokenizer for names: {e}"))?;
    let inputs: Vec<String> = session
        .inputs()
        .iter()
        .map(|input| input.name().to_owned())
        .collect();
    for name in names {
        let text = tokenizer
            .encode(format!("{PREFIX}{name}"), true)
            .map_err(|e| format!("Cannot read the name {name}: {e}"))?;
        let ids: Vec<i64> = text.get_ids().iter().map(|id| i64::from(*id)).collect();
        let shape = [1, ids.len()];
        let mut given: Vec<(&str, DynValue)> = Vec::new();
        for input in &inputs {
            let value = match input.as_str() {
                "input_ids" => Tensor::from_array((shape, ids.clone())).map(|t| t.into_dyn()),
                "attention_mask" => {
                    Tensor::from_array((shape, vec![1i64; ids.len()])).map(|t| t.into_dyn())
                }
                // The model also takes pictures and sounds, of which there are none.
                _ => Tensor::<f32>::new(&ort::memory::Allocator::default(), [0usize, 512])
                    .map(|t| t.into_dyn()),
            };
            given.push((input, value.map_err(failed)?));
        }
        let output = session.run(given).map_err(failed)?;
        let vector = output
            .get("sentence_embedding")
            .ok_or("The model for names gave no vector")?;
        let (_, vector) = vector.try_extract_tensor::<f32>().map_err(failed)?;
        if vector.len() != WIDTH {
            return Err("The model for names gave a vector of another size".into());
        }
        vectors.insert((*name).to_owned(), smaller(vector));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(name: &str, comics: usize) -> Series {
        Series {
            key: crate::series::key_of(name),
            name: name.to_owned(),
            comics,
        }
    }

    /// A vector that points `turn` away from the first axis.
    fn vector(turn: f32) -> Vec<i8> {
        let mut vector = vec![0.0; WIDTH];
        (vector[0], vector[1]) = (turn.cos(), turn.sin());
        smaller(&vector)
    }

    #[test]
    fn only_single_comics_join_what_is_near() {
        let all = [
            series("Asterix", 5),
            series("Asteriks", 1),
            series("Asterix Max", 1),
            series("Asterix 2", 1),
            series("Obelix", 1),
            series("Asterisk", 2),
        ];
        let turns = [0.0, 0.1, -0.3, 0.0, 1.0, 0.2];
        let names = all.iter().map(|s| s.name.clone());
        let vectors = names.zip(turns.map(vector)).collect();
        // Asterix Max is near enough for a misspelling but not for a longer name, and a series
        // with more comics stays as it is.
        let found = matches(&all[..5], &vectors);
        assert_eq!(found, [("asteriks".to_owned(), "asterix".to_owned())]);
        assert!(matches(&all[5..], &vectors).is_empty());
    }

    #[test]
    fn initials_and_numbers_are_not_guessed() {
        assert_eq!(limit("FMA", "Fullmetal Alchemist"), None);
        assert_eq!(limit("Spider-Man", "Spider-Man 2099"), None);
        assert_eq!(limit("Asterix", "Asteriks"), Some(NEAR));
        assert_eq!(limit("Hulk", "She-Hulk"), Some(NEAR_WITH_MORE));
    }

    #[test]
    fn vectors_are_kept_on_disk() {
        let folder = std::env::temp_dir().join(format!("paneltrail-vec-{}", std::process::id()));
        let store = folder.join("vectors.bin");
        assert!(read(&store).is_empty());
        let vectors = Vectors::from([("Żbik".to_owned(), vector(0.4)), ("B".into(), vector(2.0))]);
        write(&store, &vectors, &[]);
        assert_eq!(read(&store), vectors);
        // A file that was cut off gives what is whole.
        let data = std::fs::read(&store).unwrap();
        std::fs::write(&store, &data[..data.len() - 5]).unwrap();
        assert_eq!(read(&store).len(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
