//! The `lsp` command: a language server over standard input and output.
//! It checks open files as they are typed, shows a field's type and
//! constraint on hover, completes keys and enum members, and formats Darl
//! files. Darl files name their schema with `#:schema`; JSON, TOML, YAML,
//! and KDL files get one from the `schemas` setting.
//!
//! # Architecture
//!
//! - `position`: byte offsets to editor positions and back
//! - `context`: where the cursor is, read from the text
//! - `analysis`: an open file's kind, schema, and diagnostics
//! - `features`: hover and completion from the schema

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
use lsp_types::request::{Completion, Formatting, HoverRequest, Request as _};
use lsp_types::{
    CompletionItem, CompletionOptions, CompletionParams, CompletionResponse,
    Diagnostic as LspDiagnostic, DidChangeConfigurationParams, DidChangeTextDocumentParams,
    DidCloseTextDocumentParams, DidOpenTextDocumentParams, DocumentFormattingParams, Hover,
    HoverParams, HoverProviderCapability, InitializeParams, OneOf, PublishDiagnosticsParams,
    ServerCapabilities, TextDocumentPositionParams, TextDocumentSyncCapability,
    TextDocumentSyncKind, TextEdit, Url,
};

use self::analysis::{Kind, Settings, diagnostics, kind_of, schema_of};
use self::context::context_at;
use self::features::{completions, hover};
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
    /// The editor's text of each open file.
    documents: HashMap<Url, String>,
    /// Where relative schema paths and patterns start.
    root: Option<PathBuf>,
    settings: Settings,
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
        completion_provider: Some(CompletionOptions::default()),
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
        Self {
            connection,
            documents: HashMap::new(),
            settings: Settings::new(root.clone(), params.initialization_options.as_ref()),
            root,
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
        let (open, format) = self.config(&at.text_document.uri)?;
        let schema = schema_of(&open.path, open.text, format, &self.settings)?;
        let offset = offset_at(open.text, at.position);
        hover(&schema, &context_at(open.text, offset, format))
    }

    fn completions(&self, at: &TextDocumentPositionParams) -> Option<Vec<CompletionItem>> {
        let (open, format) = self.config(&at.text_document.uri)?;
        let schema = schema_of(&open.path, open.text, format, &self.settings)?;
        let offset = offset_at(open.text, at.position);
        Some(completions(
            &schema,
            &context_at(open.text, offset, format),
            format,
        ))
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
                self.documents.insert(document.uri.clone(), document.text);
                self.publish(&document.uri)?;
            }
            DidChangeTextDocument::METHOD => {
                let params: DidChangeTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                // Changes come whole, as the server asks.
                if let Some(change) = params.content_changes.into_iter().last() {
                    let uri = params.text_document.uri;
                    self.documents.insert(uri.clone(), change.text);
                    self.publish(&uri)?;
                }
            }
            DidCloseTextDocument::METHOD => {
                let params: DidCloseTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                let uri = params.text_document.uri;
                self.documents.remove(&uri);
                self.send_diagnostics(uri, Vec::new())?;
            }
            // A saved schema changes what the files it checks report.
            DidSaveTextDocument::METHOD => self.publish_all()?,
            DidChangeConfiguration::METHOD => {
                let params: DidChangeConfigurationParams =
                    serde_json::from_value(notification.params)?;
                let section = params
                    .settings
                    .get(SETTINGS_SECTION)
                    .unwrap_or(&params.settings);
                self.settings = Settings::new(self.root.clone(), Some(section));
                self.publish_all()?;
            }
            _ => {}
        }
        Ok(())
    }

    fn publish_all(&self) -> Result<()> {
        for uri in self.documents.keys() {
            self.publish(uri)?;
        }
        Ok(())
    }

    fn publish(&self, uri: &Url) -> Result<()> {
        let Some(open) = self.open(uri) else {
            return Ok(());
        };
        let found = diagnostics(&open.path, open.text, open.kind, &self.settings);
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
            text: self.documents.get(uri)?,
        })
    }

    /// The open configuration at `uri`, with its format.
    fn config(&self, uri: &Url) -> Option<(Open<'_>, Format)> {
        let open = self.open(uri)?;
        match open.kind {
            Kind::Config(format) => Some((open, format)),
            Kind::Schema => None,
        }
    }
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

    #[test]
    fn test_server_checks_hovers_completes_and_formats_an_open_file() {
        let dir = std::env::temp_dir().join(format!("darl-lsp-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("app.schema.darl"), SCHEMA).unwrap();
        let (server_side, client_side) = Connection::memory();
        let server = thread::spawn(move || serve(&server_side));
        let mut client = Client {
            connection: client_side,
            next_id: 0,
        };
        client.request(Initialize::METHOD, json!({ "capabilities": {} }));
        client.notify(Initialized::METHOD, json!({}));
        let uri = Url::from_file_path(dir.join("app.darl")).unwrap();
        let text = "#:schema ./app.schema.darl\n\nmode:   fast\nport: 0\n";
        client.notify(
            DidOpenTextDocument::METHOD,
            json!({ "textDocument": { "uri": uri, "languageId": "darl", "version": 1, "text": text } }),
        );
        let found = client.diagnostics();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0]["code"], "DRL2001");
        assert_eq!(found[0]["range"]["start"]["line"], 3);

        let at = |line: u32, character: u32| json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } });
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
        assert!(new_text.contains("mode: fast\n"), "{new_text}");

        client.request(Shutdown::METHOD, Json::Null);
        client.notify(Exit::METHOD, Json::Null);
        server.join().unwrap().unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }
}
