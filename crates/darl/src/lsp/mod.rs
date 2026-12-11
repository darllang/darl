//! The `lsp` command: a language server over standard input and output.
//! It checks open files as they are typed, against the editor's text of
//! any open schema; shows a field's type and constraint on hover; completes
//! keys, enum members, and type names; goes to a field's or type's
//! declaration; fixes misspelled names; and formats Darl files. Darl files
//! name their schema with `#:schema`; JSON, TOML, YAML, and KDL files get
//! one from the `schemas` setting.
//!
//! # Architecture
//!
//! - `position`: byte offsets to editor positions and back
//! - `context`: where the cursor is, read from the text
//! - `analysis`: an open file's kind, schema, and diagnostics
//! - `features`: hover, completion, and definitions from the schema

mod analysis;
mod context;
mod features;
mod position;

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;

use darl::value::{Format, SourceMap};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::notification::{
    DidChangeConfiguration, DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument,
    DidSaveTextDocument, Notification as _, PublishDiagnostics,
};
use lsp_types::request::{
    CodeActionRequest, Completion, Formatting, GotoDefinition, HoverRequest, Request as _,
};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CodeActionParams,
    CodeActionProviderCapability, CompletionItem, CompletionOptions, CompletionParams,
    CompletionResponse, Diagnostic as LspDiagnostic, DidChangeConfigurationParams,
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    DocumentFormattingParams, GotoDefinitionParams, GotoDefinitionResponse, Hover, HoverParams,
    HoverProviderCapability, InitializeParams, Location, OneOf, PublishDiagnosticsParams, Range,
    ServerCapabilities, TextDocumentPositionParams, TextDocumentSyncCapability,
    TextDocumentSyncKind, TextEdit, Url, WorkspaceEdit,
};

use self::analysis::{
    Kind, REPLACEMENT_KEY, Settings, Workspace, diagnostics, kind_of, on_schema_directive,
    parse_schema, schema_of, schema_path,
};
use self::context::{context_at, in_type_position, word_at};
use self::features::{
    completions, definition, hover, type_completions, type_definition, type_hover,
};
use self::position::{offset_at, range_of};
use super::Result;
use super::fmt::{Outcome, format_text};

// ========================================================================
// Constants
// ========================================================================

/// The section of the client's settings the server reads.
const SETTINGS_SECTION: &str = "darl";

// ========================================================================
// Data Structures
// ========================================================================

struct Server<'a> {
    connection: &'a Connection,
    /// Where relative schema paths and patterns start.
    root: Option<PathBuf>,
    workspace: Workspace,
}

/// An open file the server reads.
struct Open<'a> {
    kind: Kind,
    path: PathBuf,
    text: &'a str,
}

// ========================================================================
// Command
// ========================================================================

/// Serves the client on standard input and output until it exits.
pub(crate) fn run() -> Result<ExitCode> {
    let (connection, threads) = Connection::stdio();
    serve(&connection)?;
    // The writer thread ends once the last sender is gone.
    drop(connection);
    threads.join()?;
    Ok(ExitCode::SUCCESS)
}

/// Answers the client on `connection` until it shuts the server down.
fn serve(connection: &Connection) -> Result<()> {
    let capabilities = ServerCapabilities {
        code_action_provider: Some(CodeActionProviderCapability::Simple(true)),
        completion_provider: Some(CompletionOptions::default()),
        definition_provider: Some(OneOf::Left(true)),
        document_formatting_provider: Some(OneOf::Left(true)),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        ..ServerCapabilities::default()
    };
    let params = connection.initialize(serde_json::to_value(capabilities)?)?;
    let params: InitializeParams = serde_json::from_value(params)?;
    let mut server = Server::new(connection, &params);
    for message in &connection.receiver {
        match message {
            Message::Request(request) => {
                if connection.handle_shutdown(&request)? {
                    return Ok(());
                }
                server.request(request)?;
            }
            Message::Notification(notification) => server.notification(notification)?,
            Message::Response(_) => {}
        }
    }
    Ok(())
}

// ========================================================================
// Server
// ========================================================================

impl<'a> Server<'a> {
    fn new(connection: &'a Connection, params: &InitializeParams) -> Self {
        #[allow(deprecated, reason = "older clients send only the root URI")]
        let root_uri = params
            .workspace_folders
            .as_ref()
            .and_then(|folders| folders.first())
            .map(|folder| &folder.uri)
            .or(params.root_uri.as_ref());
        let root = root_uri.and_then(|uri| uri.to_file_path().ok());
        let settings = Settings::new(root.clone(), params.initialization_options.as_ref());
        Self {
            connection,
            root,
            workspace: Workspace {
                documents: HashMap::new(),
                settings,
            },
        }
    }

    // --------------------------------------------------------------
    // Requests
    // --------------------------------------------------------------

    fn request(&self, request: Request) -> Result<()> {
        let id = request.id.clone();
        let response = match request.method.as_str() {
            HoverRequest::METHOD => {
                let params: HoverParams = serde_json::from_value(request.params)?;
                Response::new_ok(id, self.hover(&params.text_document_position_params))
            }
            Completion::METHOD => {
                let params: CompletionParams = serde_json::from_value(request.params)?;
                let items = self.completions(&params.text_document_position);
                Response::new_ok(id, items.map(CompletionResponse::Array))
            }
            Formatting::METHOD => {
                let params: DocumentFormattingParams = serde_json::from_value(request.params)?;
                Response::new_ok(id, self.format(&params.text_document.uri)?)
            }
            GotoDefinition::METHOD => {
                let params: GotoDefinitionParams = serde_json::from_value(request.params)?;
                let found = self.definition(&params.text_document_position_params);
                Response::new_ok(id, found.map(GotoDefinitionResponse::Scalar))
            }
            CodeActionRequest::METHOD => {
                let params: CodeActionParams = serde_json::from_value(request.params)?;
                Response::new_ok(id, fixes(&params))
            }
            method => Response::new_err(
                id,
                ErrorCode::MethodNotFound as i32,
                format!("unknown method {method}"),
            ),
        };
        self.connection.sender.send(response.into())?;
        Ok(())
    }

    fn hover(&self, at: &TextDocumentPositionParams) -> Option<Hover> {
        let open = self.open(&at.text_document.uri)?;
        let offset = offset_at(open.text, at.position);
        match open.kind {
            Kind::Config(format) => {
                let loaded = schema_of(&open.path, open.text, format, &self.workspace)?;
                hover(&loaded.schema, &context_at(open.text, offset, format))
            }
            Kind::Schema => {
                let loaded = parse_schema(&open.path, open.text);
                type_hover(
                    loaded.as_ref().map(|loaded| &loaded.schema),
                    word_at(open.text, offset)?,
                )
            }
        }
    }

    fn completions(&self, at: &TextDocumentPositionParams) -> Option<Vec<CompletionItem>> {
        let open = self.open(&at.text_document.uri)?;
        let offset = offset_at(open.text, at.position);
        match open.kind {
            Kind::Config(format) => {
                let loaded = schema_of(&open.path, open.text, format, &self.workspace)?;
                let context = context_at(open.text, offset, format);
                Some(completions(&loaded.schema, &context, format))
            }
            Kind::Schema => {
                if !in_type_position(open.text, offset) {
                    return None;
                }
                let loaded = parse_schema(&open.path, open.text);
                Some(type_completions(
                    loaded.as_ref().map(|loaded| &loaded.schema),
                ))
            }
        }
    }

    /// The declaration of the field a configuration's line writes, the
    /// schema a `#:schema` line names, or the type a schema names.
    fn definition(&self, at: &TextDocumentPositionParams) -> Option<Location> {
        let open = self.open(&at.text_document.uri)?;
        let offset = offset_at(open.text, at.position);
        match open.kind {
            Kind::Config(format) if on_schema_directive(open.text, offset) => {
                let target = schema_path(&open.path, open.text, format, &self.workspace.settings)?;
                Some(Location {
                    uri: Url::from_file_path(target).ok()?,
                    range: Range::default(),
                })
            }
            Kind::Config(format) => {
                let loaded = schema_of(&open.path, open.text, format, &self.workspace)?;
                definition(&loaded, &context_at(open.text, offset, format))
            }
            Kind::Schema => {
                let loaded = parse_schema(&open.path, open.text)?;
                type_definition(&loaded, word_at(open.text, offset)?)
            }
        }
    }

    /// The edit that lays a Darl file out as `darl fmt` does; none when it
    /// is formatted already or has problems, which its diagnostics show.
    fn format(&self, uri: &Url) -> Result<Option<Vec<TextEdit>>> {
        let Some(open) = self.open(uri) else {
            return Ok(None);
        };
        let schema = match open.kind {
            Kind::Schema => true,
            Kind::Config(Format::Darl) => false,
            Kind::Config(_) => return Ok(None),
        };
        let name = open.path.display().to_string();
        let formatted = format_text(&mut SourceMap::new(), &name, open.text, schema)?;
        Ok(match formatted.outcome {
            Outcome::Changed(new_text) => Some(vec![TextEdit {
                range: range_of(open.text, 0, open.text.len()),
                new_text,
            }]),
            Outcome::Failed(_) | Outcome::Unchanged => None,
        })
    }

    // --------------------------------------------------------------
    // Notifications
    // --------------------------------------------------------------

    fn notification(&mut self, notification: Notification) -> Result<()> {
        match notification.method.as_str() {
            DidOpenTextDocument::METHOD => {
                let params: DidOpenTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                let document = params.text_document;
                self.workspace
                    .documents
                    .insert(document.uri.clone(), document.text);
                self.publish_changed(&document.uri)?;
            }
            DidChangeTextDocument::METHOD => {
                let params: DidChangeTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                // Changes come whole, as the server asks.
                if let Some(change) = params.content_changes.into_iter().last() {
                    let uri = params.text_document.uri;
                    self.workspace.documents.insert(uri.clone(), change.text);
                    self.publish_changed(&uri)?;
                }
            }
            DidCloseTextDocument::METHOD => {
                let params: DidCloseTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                let uri = params.text_document.uri;
                self.workspace.documents.remove(&uri);
                self.send_diagnostics(uri.clone(), Vec::new())?;
                // The files a closed schema checks now read it from disk.
                if is_schema_uri(&uri) {
                    self.publish_all()?;
                }
            }
            // A schema saved elsewhere, or imported, may have changed.
            DidSaveTextDocument::METHOD => self.publish_all()?,
            DidChangeConfiguration::METHOD => {
                let params: DidChangeConfigurationParams =
                    serde_json::from_value(notification.params)?;
                let section = params
                    .settings
                    .get(SETTINGS_SECTION)
                    .unwrap_or(&params.settings);
                self.workspace.settings = Settings::new(self.root.clone(), Some(section));
                self.publish_all()?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Rechecks the file at `uri`, and every open file when it is a schema,
    /// since the files it checks read the editor's text of it.
    fn publish_changed(&self, uri: &Url) -> Result<()> {
        if is_schema_uri(uri) {
            self.publish_all()
        } else {
            self.publish(uri)
        }
    }

    fn publish_all(&self) -> Result<()> {
        for uri in self.workspace.documents.keys() {
            self.publish(uri)?;
        }
        Ok(())
    }

    fn publish(&self, uri: &Url) -> Result<()> {
        let Some(open) = self.open(uri) else {
            return Ok(());
        };
        let found = diagnostics(&open.path, open.text, open.kind, &self.workspace);
        self.send_diagnostics(uri.clone(), found)
    }

    fn send_diagnostics(&self, uri: Url, diagnostics: Vec<LspDiagnostic>) -> Result<()> {
        let params = PublishDiagnosticsParams {
            uri,
            diagnostics,
            version: None,
        };
        let notification = Notification::new(PublishDiagnostics::METHOD.to_owned(), params);
        self.connection.sender.send(notification.into())?;
        Ok(())
    }

    // --------------------------------------------------------------
    // Documents
    // --------------------------------------------------------------

    fn open(&self, uri: &Url) -> Option<Open<'_>> {
        let path = uri.to_file_path().ok()?;
        Some(Open {
            kind: kind_of(&path)?,
            path,
            text: self.workspace.documents.get(uri)?,
        })
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// A fix for each diagnostic in the request that carries a replacement:
/// the name a misspelled key, type, or enum member was probably meant to be.
fn fixes(params: &CodeActionParams) -> Vec<CodeActionOrCommand> {
    params
        .context
        .diagnostics
        .iter()
        .filter_map(|diagnostic| {
            let new_text = diagnostic.data.as_ref()?.get(REPLACEMENT_KEY)?.as_str()?;
            let edit = TextEdit {
                range: diagnostic.range,
                new_text: new_text.to_owned(),
            };
            let changes = HashMap::from([(params.text_document.uri.clone(), vec![edit])]);
            Some(CodeActionOrCommand::CodeAction(CodeAction {
                title: format!("Change to {new_text}"),
                kind: Some(CodeActionKind::QUICKFIX),
                diagnostics: Some(vec![diagnostic.clone()]),
                edit: Some(WorkspaceEdit {
                    changes: Some(changes),
                    ..WorkspaceEdit::default()
                }),
                is_preferred: Some(true),
                ..CodeAction::default()
            }))
        })
        .collect()
}

fn is_schema_uri(uri: &Url) -> bool {
    uri.to_file_path()
        .ok()
        .and_then(|path| kind_of(&path))
        .is_some_and(|kind| kind == Kind::Schema)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::fs;
    use std::thread;

    use lsp_types::notification::{Exit, Initialized};
    use lsp_types::request::{Initialize, Shutdown};
    use serde_json::{Value as Json, json};

    use super::*;

    const SCHEMA: &str =
        "#:darl 0.0\n\ntype Mode = enum { fast, safe }\n\nmode: Mode\nport: Int where it > 0\n";

    /// A client on the other end of an in-memory connection.
    struct Client {
        connection: Connection,
        next_id: i32,
    }

    impl Client {
        fn request(&mut self, method: &str, params: Json) -> Json {
            self.next_id += 1;
            let request = Request::new(self.next_id.into(), method.to_owned(), params);
            self.connection.sender.send(request.into()).unwrap();
            loop {
                if let Message::Response(response) = self.connection.receiver.recv().unwrap() {
                    return response.response_result.unwrap_or_default();
                }
            }
        }

        fn notify(&self, method: &str, params: Json) {
            let notification = Notification::new(method.to_owned(), params);
            self.connection.sender.send(notification.into()).unwrap();
        }

        /// The diagnostics the server publishes next for `uri`.
        fn diagnostics_for(&self, uri: &Url) -> Vec<Json> {
            loop {
                if let Message::Notification(notification) =
                    self.connection.receiver.recv().unwrap()
                    && notification.method == PublishDiagnostics::METHOD
                    && notification.params["uri"] == uri.as_str()
                {
                    return notification.params["diagnostics"]
                        .as_array()
                        .unwrap()
                        .clone();
                }
            }
        }

        /// The diagnostics the server publishes next.
        fn diagnostics(&self) -> Vec<Json> {
            loop {
                if let Message::Notification(notification) =
                    self.connection.receiver.recv().unwrap()
                    && notification.method == PublishDiagnostics::METHOD
                {
                    return notification.params["diagnostics"]
                        .as_array()
                        .unwrap()
                        .clone();
                }
            }
        }
    }

    /// A server on its own thread, initialized, and its client.
    fn start() -> (Client, thread::JoinHandle<Result<()>>) {
        let (server_side, client_side) = Connection::memory();
        let server = thread::spawn(move || serve(&server_side));
        let mut client = Client {
            connection: client_side,
            next_id: 0,
        };
        client.request(Initialize::METHOD, json!({ "capabilities": {} }));
        client.notify(Initialized::METHOD, json!({}));
        (client, server)
    }

    fn stop(mut client: Client, server: thread::JoinHandle<Result<()>>) {
        client.request(Shutdown::METHOD, Json::Null);
        client.notify(Exit::METHOD, Json::Null);
        server.join().unwrap().unwrap();
    }

    fn position(uri: &Url, line: u32, character: u32) -> Json {
        json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } })
    }

    #[test]
    fn test_server_reads_open_schemas_goes_to_definitions_and_fixes_names() {
        let dir = std::env::temp_dir().join(format!("darl-lsp-defs-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("app.schema.darl"), SCHEMA).unwrap();
        let (mut client, server) = start();
        let config = Url::from_file_path(dir.join("app.darl")).unwrap();
        let text = "#:schema ./app.schema.darl\n\nmode = fast\nprot = 1\n";
        client.notify(
            DidOpenTextDocument::METHOD,
            json!({ "textDocument": { "uri": config, "languageId": "darl", "version": 1, "text": text } }),
        );
        let found = client.diagnostics_for(&config);
        let unknown = found
            .iter()
            .find(|diagnostic| diagnostic["code"] == "DRL2004")
            .expect("prot is an unknown key");
        let actions = client.request(
            CodeActionRequest::METHOD,
            json!({
                "textDocument": { "uri": config },
                "range": unknown["range"],
                "context": { "diagnostics": [unknown] },
            }),
        );
        let edit = &actions[0]["edit"]["changes"][config.as_str()][0];
        assert_eq!(edit["newText"], "port");
        assert_eq!(edit["range"]["start"]["line"], 3);

        // Hover, go to `mode`'s field, and to the schema from its line.
        let found = client.request(GotoDefinition::METHOD, position(&config, 2, 1));
        let schema_uri = Url::from_file_path(dir.join("app.schema.darl")).unwrap();
        assert_eq!(found["uri"], schema_uri.as_str());
        assert_eq!(found["range"]["start"]["line"], 4, "mode: Mode");
        let found = client.request(GotoDefinition::METHOD, position(&config, 0, 3));
        assert_eq!(found["uri"], schema_uri.as_str());

        // Opening the schema with `port` renamed to `prot` clears the error
        // before the schema is saved.
        let edited = SCHEMA.replace("port:", "prot:");
        client.notify(
            DidOpenTextDocument::METHOD,
            json!({ "textDocument": { "uri": schema_uri, "languageId": "darl", "version": 1, "text": edited } }),
        );
        let found = client.diagnostics_for(&config);
        assert!(found.is_empty(), "{found:?}");

        // In the schema: a type's hover, its declaration, and type names.
        let hovered = client.request(HoverRequest::METHOD, position(&schema_uri, 4, 7));
        let shown = hovered["contents"]["value"].as_str().unwrap();
        assert!(shown.contains("type Mode = enum { fast, safe }"), "{shown}");
        let found = client.request(GotoDefinition::METHOD, position(&schema_uri, 4, 7));
        assert_eq!(found["range"]["start"]["line"], 2, "type Mode");
        let completed = client.request(Completion::METHOD, position(&schema_uri, 4, 6));
        let labels: Vec<&str> = completed
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["label"].as_str().unwrap())
            .collect();
        for name in ["Int", "K8sCpu", "Mode"] {
            assert!(labels.contains(&name), "{name} in {labels:?}");
        }

        stop(client, server);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn test_server_checks_hovers_completes_and_formats_an_open_file() {
        let dir = std::env::temp_dir().join(format!("darl-lsp-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("app.schema.darl"), SCHEMA).unwrap();
        let (mut client, server) = start();
        let uri = Url::from_file_path(dir.join("app.darl")).unwrap();
        let text = "#:schema ./app.schema.darl\n\nmode =   fast\nport = 0\n";
        client.notify(
            DidOpenTextDocument::METHOD,
            json!({ "textDocument": { "uri": uri, "languageId": "darl", "version": 1, "text": text } }),
        );
        let found = client.diagnostics();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0]["code"], "DRL2001");
        assert_eq!(found[0]["range"]["start"]["line"], 3);

        let at = |line, character| position(&uri, line, character);
        let hovered = client.request(HoverRequest::METHOD, at(3, 1));
        let shown = hovered["contents"]["value"].as_str().unwrap();
        assert!(shown.contains("port: Int where it > 0"), "{shown}");
        let completed = client.request(Completion::METHOD, at(2, 6));
        let labels: Vec<&str> = completed
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["label"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["fast", "safe"]);
        let edits = client.request(
            Formatting::METHOD,
            json!({ "textDocument": { "uri": uri }, "options": { "tabSize": 4, "insertSpaces": true } }),
        );
        let new_text = edits[0]["newText"].as_str().unwrap();
        assert!(new_text.contains("mode = fast\n"), "{new_text}");

        stop(client, server);
        fs::remove_dir_all(&dir).unwrap();
    }
}
