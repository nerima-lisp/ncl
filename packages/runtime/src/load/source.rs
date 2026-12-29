use super::read_options::apply_current_read_flags;
use super::support::in_package_name;
use super::top_level::eval_top_level;
use super::{current_read_options, print_loaded_value};
use crate::evalwhen::TopLevelMode;
use crate::{Evaluation, RuntimeError, compile};
use ncl_object::{HeapRootedWord, Word};
use ncl_reader::{ReadOptions, Readtable, StringSource, read};
use ncl_readtables::Readtable as ObjectReadtable;

pub fn source_forms(runtime: &mut Evaluation<'_>, source: &str) -> Result<Word, RuntimeError> {
    source_forms_with_print(runtime, source, TopLevelMode::Execute, false, false)
}

pub fn source_forms_with_mode(
    runtime: &mut Evaluation<'_>,
    source: &str,
    mode: TopLevelMode,
) -> Result<Word, RuntimeError> {
    source_forms_with_print(runtime, source, mode, false, true)
}

pub(super) fn source_forms_with_print(
    runtime: &mut Evaluation<'_>,
    source: &str,
    mode: TopLevelMode,
    print_results: bool,
    use_dynamic_reader: bool,
) -> Result<Word, RuntimeError> {
    source_forms_inner(
        runtime,
        source,
        mode,
        print_results,
        use_dynamic_reader,
        None,
    )
}

pub fn source_forms_with_capture(
    runtime: &mut Evaluation<'_>,
    source: &str,
    mode: TopLevelMode,
    capture: &mut compile::graph::Capture,
) -> Result<Word, RuntimeError> {
    source_forms_inner(runtime, source, mode, false, true, Some(capture))
}

fn source_forms_inner(
    runtime: &mut Evaluation<'_>,
    source: &str,
    mode: TopLevelMode,
    print_results: bool,
    use_dynamic_reader: bool,
    mut capture: Option<&mut compile::graph::Capture>,
) -> Result<Word, RuntimeError> {
    let mut input = StringSource::new(source);
    let mut options = None;
    let result_root = HeapRootedWord::new(runtime.context, Word::NIL)?;

    // Read one form, evaluate it, then read the next: package markers such as
    // `cl-bench:` only resolve once a preceding `defpackage`/`in-package` in
    // this same file has run, so the two steps must interleave rather than
    // reading every form up front.
    let loaded = (|| {
        loop {
            let mut current_options = if use_dynamic_reader {
                current_read_options(runtime, options.take())?
            } else {
                match options.take() {
                    Some(options) => options,
                    None => ReadOptions::standard(runtime.context, &runtime.access.object)?,
                }
            };
            if !use_dynamic_reader {
                let readtable_root = HeapRootedWord::new(
                    runtime.context,
                    current_options.readtable().object().as_word(),
                )?;
                apply_current_read_flags(runtime, &mut current_options)?;
                current_options.set_readtable(Readtable::from_object(ObjectReadtable::from_word(
                    readtable_root.get(),
                )));
            }
            let Some(form) = read(
                runtime.context,
                &runtime.access.object,
                &mut input,
                &current_options,
            )?
            else {
                break;
            };
            let form = HeapRootedWord::new(runtime.context, form)?;
            if let Some(capture) = capture.as_deref_mut() {
                let readtable = HeapRootedWord::new(
                    runtime.context,
                    current_options.readtable().object().as_word(),
                )?;
                capture.form(runtime, form.get())?;
                current_options.set_readtable(Readtable::from_object(ObjectReadtable::from_word(
                    readtable.get(),
                )));
            }
            let package = if use_dynamic_reader {
                None
            } else {
                in_package_name(runtime.context, form.get())?
            };
            result_root.set(eval_top_level(
                runtime,
                &mut current_options,
                form.get(),
                mode,
            )?);
            if let Some(package) = package {
                current_options.set_current_package(package)?;
            }
            if print_results {
                print_loaded_value(runtime.context, &runtime.access.object, result_root.get())?;
            }
            options = Some(current_options);
        }
        Ok(result_root.get())
    })();
    result_root
        .release()
        .map_err(|_| RuntimeError::Native("load: result root stack corrupted".to_owned()))?;
    loaded
}

pub(super) fn fasl_forms(
    runtime: &mut Evaluation<'_>,
    graph: compile::graph::Graph,
    print_results: bool,
) -> Result<Word, RuntimeError> {
    let mut restore = compile::graph::Restore::new(runtime, graph)?;
    let forms = restore.forms().to_vec();
    let result = HeapRootedWord::new(runtime.context, Word::NIL)?;
    for id in forms {
        let form = restore.form(runtime, id)?;
        let form = HeapRootedWord::new(runtime.context, form)?;
        let mut current_options = current_read_options(runtime, None)?;
        result.set(eval_top_level(
            runtime,
            &mut current_options,
            form.get(),
            TopLevelMode::LoadFasl {
                compile_time_too: false,
            },
        )?);
        if print_results {
            print_loaded_value(runtime.context, &runtime.access.object, result.get())?;
        }
    }
    Ok(result.get())
}

#[cfg(test)]
mod tests {
    use super::fasl_forms;
    use crate::Runtime;
    use crate::compile::graph::{Graph, Node};
    use ncl_object::Word;

    #[test]
    fn fasl_print_writes_the_loaded_value() -> Result<(), Box<dyn std::error::Error>> {
        let mut runtime = Runtime::new()?;
        runtime.eval(
            "(defparameter *fasl-print-output* (make-string-output-stream))
             (setq *standard-output* *fasl-print-output*)",
        )?;
        let graph = Graph {
            forms: vec![0],
            nodes: vec![Node::Fixnum(42)],
        };
        let value = runtime.with_evaluator_access(|runtime| fasl_forms(runtime, graph, true))?;
        assert_eq!(value, Word::fixnum(42));
        let position =
            runtime.eval("(search \"42\" (get-output-stream-string *fasl-print-output*))")?;
        assert_eq!(position, Word::fixnum(0));
        Ok(())
    }
}
