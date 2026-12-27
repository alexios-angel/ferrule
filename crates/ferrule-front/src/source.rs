//! The files that were read, and places in them.

use ferrule_kore::Error;

/// Where something starts: a file, and a byte in it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) struct Place {
    pub(crate) file: u32,
    pub(crate) at: u32,
}

impl Place {
    /// The place that is this many bytes further on.
    pub(crate) fn after(self, bytes: usize) -> Place {
        Place { at: self.at + number(bytes), ..self }
    }
}

/// A file that was read.
pub(crate) struct Source {
    pub(crate) name: String,
    pub(crate) text: String,
}

/// Every file of a definition.
#[derive(Default)]
pub(crate) struct Sources {
    pub(crate) files: Vec<Source>,
}

impl Sources {
    pub(crate) fn add(&mut self, name: &str, text: String) -> u32 {
        self.files.push(Source { name: name.to_owned(), text });
        number(self.files.len() - 1)
    }

    pub(crate) fn text(&self, file: u32) -> &str {
        &self.files[file as usize].text
    }

    /// The file, the line and the column of a place, for the notes in KORE.
    pub(crate) fn locate(&self, place: Place) -> (&str, usize, usize) {
        let source = &self.files[place.file as usize];
        let before = &source.text[..(place.at as usize).min(source.text.len())];
        let line_start = before.rfind('\n').map_or(0, |at| at + 1);
        (&source.name, before.matches('\n').count() + 1, place.at as usize - line_start + 1)
    }

    pub(crate) fn error(&self, place: Place, message: impl Into<String>) -> Error {
        let source = &self.files[place.file as usize];
        let mut at = (place.at as usize).min(source.text.len());
        while !source.text.is_char_boundary(at) {
            at -= 1;
        }
        Error::at(&source.name, &source.text, at, message)
    }
}

/// Anything that a file has fits in 32 bits, because no file of 4 GB is read.
pub(crate) fn number(length: usize) -> u32 {
    u32::try_from(length).expect("a definition has fewer than 2^32 parts")
}

/// What is wrong, and where. [`Sources::error`] turns it into an error with a line.
pub(crate) type Problem = (Place, String);

pub(crate) fn problem<T>(place: Place, message: impl Into<String>) -> Result<T, Problem> {
    Err((place, message.into()))
}
