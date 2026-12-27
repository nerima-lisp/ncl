//! NCL command-line entry point.

use std::ffi::{OsStr, OsString};
use std::io::{BufRead, Write};

fn main() -> std::process::ExitCode {
    let (runtime_options, arguments) = match parse_runtime_options(std::env::args_os().skip(1)) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("ncl: {error}");
            return std::process::ExitCode::from(2);
        }
    };
    let mut arguments = arguments.into_iter();
    let mode = arguments.next();
    match mode.as_deref().map(OsStr::to_string_lossy).as_deref() {
        Some("--version" | "-V") => {
            println!("ncl {}", env!("CARGO_PKG_VERSION"));
            std::process::ExitCode::SUCCESS
        }
        Some("--eval") => {
            let source = match required_eval_source(&mut arguments) {
                Ok(source) => source,
                Err(code) => return code,
            };
            if arguments.next().is_some() {
                eprintln!("--eval accepts exactly one source string");
                return std::process::ExitCode::from(2);
            }
            let mut runtime = match ncl_runtime::Runtime::with_options(runtime_options) {
                Ok(runtime) => runtime,
                Err(error) => {
                    eprintln!("ncl: {error}");
                    return std::process::ExitCode::from(1);
                }
            };
            let result = runtime
                .compile(&source)
                .map(|value| runtime.format_result(value));
            match result {
                Ok(value) => {
                    println!("{value}");
                    std::process::ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("ncl: {error}");
                    std::process::ExitCode::from(1)
                }
            }
        }
        Some(mode @ ("--load" | "--script" | "--compile-file")) => {
            let Some(path) = arguments.next() else {
                eprintln!("{mode} requires a file path");
                return std::process::ExitCode::from(2);
            };
            if arguments.next().is_some() {
                eprintln!("{mode} accepts exactly one file path");
                return std::process::ExitCode::from(2);
            }
            let mut runtime = match ncl_runtime::Runtime::with_options(runtime_options) {
                Ok(runtime) => runtime,
                Err(error) => {
                    eprintln!("ncl: {error}");
                    return std::process::ExitCode::from(1);
                }
            };
            let result = if mode == "--compile-file" {
                runtime
                    .compile_file(&path)
                    .map(|(fasl, failure)| (Some(fasl.display().to_string()), failure))
            } else {
                runtime
                    .load_file(&path)
                    .map(|value| {
                        (
                            (mode != "--script").then(|| runtime.format_result(value)),
                            false,
                        )
                    })
            };
            match result {
                Ok((printed, failure)) => {
                    if let Some(text) = printed {
                        println!("{text}");
                    }
                    if failure {
                        std::process::ExitCode::from(1)
                    } else {
                        std::process::ExitCode::SUCCESS
                    }
                }
                Err(error) => {
                    eprintln!("ncl: {error}");
                    std::process::ExitCode::from(1)
                }
            }
        }
        Some(argument) => {
            eprintln!("unsupported option: {argument}");
            std::process::ExitCode::from(2)
        }
        None => repl(runtime_options),
    }
}

fn required_eval_source(
    arguments: &mut impl Iterator<Item = OsString>,
) -> Result<String, std::process::ExitCode> {
    let source = arguments.next().ok_or_else(|| {
        eprintln!("--eval requires a source string");
        std::process::ExitCode::from(2)
    })?;
    source.into_string().map_err(|_| {
        eprintln!("--eval requires a source string in UTF-8");
        std::process::ExitCode::from(2)
    })
}

fn parse_runtime_options(
    arguments: impl Iterator<Item = OsString>,
) -> Result<(ncl_runtime::RuntimeOptions, Vec<OsString>), String> {
    let mut options = ncl_runtime::RuntimeOptions::default();
    let mut remaining = Vec::new();
    let mut parsing_options = true;
    for argument in arguments {
        if let Some(option) = argument.to_str().filter(|_| parsing_options) {
            if option == "--opt-diagnostics" {
                options.opt_diagnostics = true;
                continue;
            }
            if let Some(mode) = option.strip_prefix("--optimization=") {
                options.optimization = if mode == "default" {
                    ncl_runtime::OptimizationMode::Default
                } else if mode == "off" {
                    ncl_runtime::OptimizationMode::Off
                } else {
                    return Err(format!("unsupported optimization mode {mode:?}"));
                };
                continue;
            }
            if let Some(size) = option.strip_prefix("--dynamic-space-size=") {
                options.dynamic_space_size = size
                    .parse::<ncl_sys::DynamicSpaceSize>()
                    .map_err(|error| format!("invalid dynamic space size {size:?}: {error}"))?;
                continue;
            }
        }
        parsing_options = false;
        remaining.push(argument);
    }
    Ok((options, remaining))
}

fn repl(options: ncl_runtime::RuntimeOptions) -> std::process::ExitCode {
    let mut runtime = match ncl_runtime::Runtime::with_options(options) {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("ncl: {error}");
            return std::process::ExitCode::from(1);
        }
    };
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut line = String::new();
    let mut form = String::new();
    loop {
        eprint!("> ");
        if let Err(error) = std::io::stderr().flush() {
            eprintln!("ncl: {error}");
            return std::process::ExitCode::from(1);
        }
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                form.push_str(&line);
                match runtime.eval(&form) {
                    Ok(value) => println!("{}", runtime.format_result(value)),
                    Err(error) if error.is_incomplete_read() => {
                        continue;
                    }
                    Err(error) => {
                        eprintln!("ncl: {error}");
                    }
                }
                form.clear();
            }
            Err(error) => {
                eprintln!("ncl: {error}");
                return std::process::ExitCode::from(1);
            }
        }
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{parse_runtime_options, required_eval_source};
    use std::ffi::OsString;

    #[test]
    fn eval_without_source_returns_the_usage_error() {
        let mut arguments = std::iter::empty::<OsString>();

        assert_eq!(
            required_eval_source(&mut arguments),
            Err(std::process::ExitCode::from(2))
        );
    }

    #[test]
    fn regular_ncl_diagnostics_set_the_runtime_pass_option() {
        let (options, arguments) = parse_runtime_options(
            ["--opt-diagnostics", "--script", "driver.lisp"]
                .into_iter()
                .map(OsString::from),
        )
        .unwrap_or_else(|error| panic!("options: {error}"));
        assert!(options.opt_diagnostics);
        assert_eq!(arguments, ["--script", "driver.lisp"]);
    }
}
