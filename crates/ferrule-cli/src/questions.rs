//! Questions about what a program does for every input.

use crate::{Effort, Source, load, read_program};
use clap::{Args, Subcommand};
use ferrule_symbolic::{Always, Asked, Case, GaveUp, Options};
use ferrule_term::TermId;
use std::path::PathBuf;

/// To add a question, add it here and to [`Question::answer`].
#[derive(Subcommand)]
pub(crate) enum Question {
    /// Say whether a program's result is true, which is anything but 0, for every input
    Always(About),
    /// Print every value that a program's result can have, with an input for each
    Values {
        #[command(flatten)]
        about: About,
        /// Give up if there are more values than this
        #[arg(long, value_name = "COUNT", default_value_t = 64)]
        at_most: usize,
    },
    /// Print what a program works out from its arguments, registers and memory
    Summarize(About),
}

/// What a question is about.
#[derive(Args)]
pub(crate) struct About {
    #[command(flatten)]
    source: Source,
    /// The program in its own language, or as KORE text if the definition or this file is .kore
    program: PathBuf,
    #[command(flatten)]
    effort: Effort,
}

impl Question {
    pub(crate) fn answer(&self) -> Result<String, String> {
        match self {
            Question::Always(about) => about.ask(|asked, show| {
                Ok(match asked.always(&mut || false)? {
                    Always::Yes => "true for every input\n".to_owned(),
                    Always::No(input) => format!("false for {}\n", show(asked, input)),
                })
            }),
            Question::Values { about, at_most } => about.ask(|asked, show| {
                let values = asked.values(*at_most, &mut || false)?.into_iter();
                Ok(values
                    .map(|(value, input)| format!("{value} for {}\n", show(asked, input)))
                    .collect())
            }),
            Question::Summarize(about) => about
                .ask(|asked, _| Ok(asked.summarize(&mut || false)?.iter().map(describe).collect())),
        }
    }
}

/// Shows a term of the store that a question was asked in.
type Show<'a> = &'a dyn Fn(&Asked, TermId) -> String;

impl About {
    /// Asks about the program. `question` puts the answer in words.
    fn ask(
        &self,
        question: impl FnOnce(&mut Asked, Show) -> Result<String, GaveUp>,
    ) -> Result<String, String> {
        let language = load(&self.source)?;
        let mut store = language.engine.definition().new_store();
        let program = read_program(&self.program, &language, &mut store)?;
        let (solver, limits) = (self.effort.z3.clone(), self.effort.limits()?);
        let options = Options { solver, limits, save_queries: None };
        let mut asked = Asked::new(&language.engine, store, program, options);
        let show = |asked: &Asked, term| language.show(&asked.store, term);
        let answer = question(&mut asked, &show);
        let answer = answer.map_err(|why| format!("gave up: {}", why.reason))?;
        let trusted = asked.trusted.iter().map(|rule| format!("if the rule {rule} is right\n"));
        Ok(answer + &trusted.collect::<String>())
    }
}

/// One line for how a program ends, and one for each thing that it does before.
fn describe(case: &Case) -> String {
    let Case { when, end, calls, writes } = case;
    let calls = calls.iter().map(|call| format!("  calls {call}\n"));
    let writes = writes.iter().map(|(place, value)| format!("  {place} = {value}\n"));
    format!("{when}: {end}\n{}", calls.chain(writes).collect::<String>())
}
