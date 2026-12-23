// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! Writes api.txt, the list of every public name of the crate with its type:
//!
//! ```sh
//! cargo run --example api
//! ```
//!
//! Run it after a change of a public name and commit the file with the change. It reads what rustdoc knows of the crate
//! as JSON. The form of that JSON belongs to the compiler, so a new Rust version may need a change here; a part it does
//! not know stops it.

use std::env;
use std::error::Error;
use std::fs;
use std::process::Command;

use serde_json::{Map, Value};

type Lines = Result<Vec<String>, String>;

fn main() -> Result<(), Box<dyn Error>> {
    let root = env!("CARGO_MANIFEST_DIR");
    let target = format!("{root}/target/api");
    let done = Command::new(env!("CARGO"))
        .args(["rustdoc", "--quiet", "--lib", "--features", "testing", "--target-dir", &target])
        .args(["--", "-Zunstable-options", "--output-format=json"])
        .env("RUSTC_BOOTSTRAP", "1") // the JSON is not stable yet, and this lets a stable compiler write it
        .env("CARGO_ENCODED_RUSTFLAGS", "") // the crate as a user builds it, without the hooks of the tests
        .current_dir(root)
        .status()?;
    if !done.success() {
        return Err("rustdoc failed".into());
    }
    let docs: Value = serde_json::from_slice(&fs::read(format!("{target}/doc/beepy.json"))?)?;
    let index = docs["index"].as_object().ok_or("the JSON of rustdoc has no index")?;
    let mut lines = Crate { index }.module(&docs["root"], "")?;
    lines.sort_by_cached_key(|line| sort_key(line));
    fs::write(format!("{root}/api.txt"), lines.join("\n") + "\n")?;
    Ok(())
}

/// Puts everything of a type behind the type.
fn sort_key(line: &str) -> (String, String) {
    let name = line.split_whitespace().find(|word| word.starts_with(char::is_uppercase) || word.contains("::"));
    let name = name.unwrap_or(line).trim_start_matches("resources::");
    let owner = name.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default();
    let is_type = line.contains("struct ") || line.contains("enum ");
    (owner.to_owned(), format!("{}{name}", if is_type { ' ' } else { '~' }))
}

struct Crate<'a> {
    index: &'a Map<String, Value>,
}

impl Crate<'_> {
    fn item(&self, id: &Value) -> Result<&Value, String> {
        self.index.get(&id.to_string()).ok_or_else(|| format!("rustdoc has no item {id}"))
    }

    fn items<'b>(&'b self, ids: &'b Value) -> impl Iterator<Item = Result<&'b Value, String>> {
        ids.as_array().into_iter().flatten().filter(|id| !id.is_null()).map(|id| self.item(id))
    }

    fn module(&self, id: &Value, path: &str) -> Lines {
        let mut lines = Vec::new();
        for item in self.items(&self.item(id)?["inner"]["module"]["items"]) {
            let item = item?;
            let (kind, inner) = kind_of(item)?;
            match kind {
                "module" => lines.extend(self.module(&item["id"], &format!("{path}{}::", text(&item["name"])?))?),
                "use" => lines.extend(self.type_(self.item(&inner["id"])?, path)?),
                _ => lines.extend(self.type_(item, path)?),
            }
        }
        Ok(lines)
    }

    fn type_(&self, item: &Value, path: &str) -> Lines {
        let (kind, inner) = kind_of(item)?;
        let name = format!("{path}{}", text(&item["name"])?);
        let open = if item["attrs"].to_string().contains("non_exhaustive") { "#[non_exhaustive] " } else { "" };
        let generics = generics(&inner["generics"])?;
        let mut lines = Vec::new();
        match kind {
            "struct" => {
                for field in self.items(&inner["kind"]["plain"]["fields"]) {
                    let field = field?;
                    let type_ = type_of(&field["inner"]["struct_field"])?;
                    lines.push(format!("field {name}.{}: {type_}", text(&field["name"])?));
                }
            }
            "enum" => {
                for variant in self.items(&inner["variants"]) {
                    let variant = variant?;
                    let values = self
                        .items(&variant["inner"]["variant"]["kind"]["tuple"])
                        .map(|value| type_of(&value?["inner"]["struct_field"]))
                        .collect::<Result<Vec<_>, _>>()?;
                    let values = if values.is_empty() { String::new() } else { format!("({})", values.join(", ")) };
                    lines.push(format!("variant {name}::{}{values}", text(&variant["name"])?));
                }
            }
            "function" => return Ok(vec![function(&name, inner)?]),
            other => return Err(format!("{name}: this script does not know the kind {other}")),
        }
        let mut traits = Vec::new();
        for block in self.items(&inner["impls"]) {
            let block = &block?["inner"]["impl"];
            if !block["blanket_impl"].is_null() || block["is_synthetic"] == true {
                continue; // every type has these
            }
            if !block["trait"].is_null() {
                traits.push(path_of(&block["trait"])?);
                continue;
            }
            for method in self.items(&block["items"]) {
                let method = method?;
                let method_name = format!("{name}::{}", text(&method["name"])?);
                lines.push(function(&method_name, &method["inner"]["function"])?);
            }
        }
        traits.retain(|name| name != "StructuralPartialEq"); // part of a derived PartialEq
        traits.sort();
        let traits = if traits.is_empty() { String::new() } else { format!(": {}", traits.join(" + ")) };
        lines.push(format!("{open}{kind} {name}{generics}{traits}"));
        Ok(lines)
    }
}

fn kind_of(item: &Value) -> Result<(&str, &Value), String> {
    let inner = item["inner"].as_object().and_then(|inner| inner.iter().next());
    inner.map(|(kind, inner)| (kind.as_str(), inner)).ok_or_else(|| format!("an item without a kind: {item}"))
}

fn text(value: &Value) -> Result<&str, String> {
    value.as_str().ok_or_else(|| format!("not a text: {value}"))
}

fn each(values: &Value, write: impl Fn(&Value) -> Result<String, String>) -> Lines {
    values.as_array().into_iter().flatten().map(write).collect()
}

/// `<T>`; what `impl` in an argument stands for is written there.
fn generics(generics: &Value) -> Result<String, String> {
    let params = generics["params"].as_array().into_iter().flatten();
    let written = params.filter(|param| param["kind"]["type"]["is_synthetic"] != true);
    let names = written.map(|param| text(&param["name"])).collect::<Result<Vec<_>, _>>()?;
    Ok(if names.is_empty() { String::new() } else { format!("<{}>", names.join(", ")) })
}

fn function(name: &str, function: &Value) -> Result<String, String> {
    let arguments = each(&function["sig"]["inputs"], |argument| {
        let (name, type_) = (text(&argument[0])?, type_of(&argument[1])?);
        Ok(match type_.as_str() {
            "Self" if name == "self" => "self".to_owned(),
            "&Self" if name == "self" => "&self".to_owned(),
            _ => format!("{name}: {type_}"),
        })
    })?;
    let is_async = if function["header"]["is_async"] == true { "async " } else { "" };
    let generics = generics(&function["generics"])?;
    let output = match &function["sig"]["output"] {
        Value::Null => String::new(),
        output => format!(" -> {}", type_of(output)?),
    };
    Ok(format!("{is_async}fn {name}{generics}({}){output}", arguments.join(", ")))
}

fn type_of(type_: &Value) -> Result<String, String> {
    let known = type_.as_object().and_then(|kinds| kinds.iter().next());
    let (kind, inner) = known.ok_or_else(|| format!("not a type: {type_}"))?;
    Ok(match kind.as_str() {
        "primitive" | "generic" => text(inner)?.to_owned(),
        "resolved_path" => path_of(inner)?,
        "slice" => format!("[{}]", type_of(inner)?),
        "tuple" => format!("({})", each(inner, type_of)?.join(", ")),
        "impl_trait" => format!("impl {}", each(inner, bound)?.join(" + ")),
        "borrowed_ref" => {
            let is_mutable = if inner["is_mutable"] == true { "mut " } else { "" };
            format!("&{is_mutable}{}", type_of(&inner["type"])?)
        }
        _ => return Err(format!("this script does not know the type {type_}")),
    })
}

fn bound(bound: &Value) -> Result<String, String> {
    match &bound["outlives"] {
        Value::Null => path_of(&bound["trait_bound"]["trait"]),
        lifetime => text(lifetime).map(str::to_owned),
    }
}

/// A path with what stands in its brackets.
fn path_of(path: &Value) -> Result<String, String> {
    let name = text(&path["path"])?;
    let name = name.rsplit("::").next().unwrap_or(name);
    let arguments = &path["args"];
    if let Some(call) = arguments.get("parenthesized") {
        return Ok(format!("{name}({})", each(&call["inputs"], type_of)?.join(", ")));
    }
    let brackets = &arguments["angle_bracketed"];
    let mut inside = each(&brackets["args"], |argument| match &argument["type"] {
        Value::Null => text(&argument["lifetime"]).map(str::to_owned),
        type_ => type_of(type_),
    })?;
    inside.extend(each(&brackets["constraints"], |constraint| {
        Ok(format!("{} = {}", text(&constraint["name"])?, type_of(&constraint["binding"]["equality"]["type"])?))
    })?);
    Ok(if inside.is_empty() { name.to_owned() } else { format!("{name}<{}>", inside.join(", ")) })
}
