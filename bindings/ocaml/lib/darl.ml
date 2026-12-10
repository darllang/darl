(* ======================================================================= *)
(* Data Structures                                                          *)
(* ======================================================================= *)

type label = {
  file : string;
  line : int;
  column : int;
  end_line : int;
  end_column : int;
  message : string option;
}

type diagnostic = {
  severity : string;
  code : string;
  name : string;
  message : string;
  notes : string list;
  labels : label list;
}

type error = { message : string; diagnostics : diagnostic list }

(* ======================================================================= *)
(* C Library                                                                *)
(* ======================================================================= *)

external native_load : string -> string = "darl_ocaml_load"
external native_version : unit -> string = "darl_ocaml_version"

let version = native_version

(* ======================================================================= *)
(* Decoding the Result                                                      *)
(* ======================================================================= *)

let label_of_json json : label =
  let open Yojson.Safe.Util in
  {
    file = member "file" json |> to_string;
    line = member "line" json |> to_int;
    column = member "column" json |> to_int;
    end_line = member "end_line" json |> to_int;
    end_column = member "end_column" json |> to_int;
    message = member "message" json |> to_string_option;
  }

let diagnostic_of_json json : diagnostic =
  let open Yojson.Safe.Util in
  {
    severity = member "severity" json |> to_string;
    code = member "code" json |> to_string;
    name = member "name" json |> to_string;
    message = member "message" json |> to_string;
    notes = member "notes" json |> to_list |> List.map to_string;
    labels = member "labels" json |> to_list |> List.map label_of_json;
  }

let diagnostics_of_json json =
  Yojson.Safe.Util.to_list json |> List.map diagnostic_of_json

(* Reads darl's result. A malformed result is a darl bug, reported as an
   error without diagnostics rather than an exception. *)
let read_result ~on_warning text =
  let open Yojson.Safe.Util in
  try
    let result = Yojson.Safe.from_string text in
    if member "ok" result |> to_bool then (
      member "warnings" result |> diagnostics_of_json |> List.iter on_warning;
      Ok (member "value" result))
    else
      Error
        {
          message = member "error" result |> to_string;
          diagnostics = member "diagnostics" result |> diagnostics_of_json;
        }
  with Yojson.Json_error reason | Type_error (reason, _) ->
    Error { message = "darl: reading the result: " ^ reason; diagnostics = [] }

(* ======================================================================= *)
(* Requests                                                                 *)
(* ======================================================================= *)

let optional key = function None -> [] | Some text -> [ (key, `String text) ]
let flag key enabled = if enabled then [ (key, `Bool true) ] else []

let schema_source ?schema ?schema_text ?schema_name () =
  match (schema, schema_text) with
  | Some path, _ -> [ ("schema", `Assoc [ ("path", `String path) ]) ]
  | None, Some text ->
      [
        ( "schema",
          `Assoc (("text", `String text) :: optional "name" schema_name) );
      ]
  | None, None -> []

let request ?schema ?schema_text ?schema_name ?bindings ?(env = false)
    ?(template = false) ?(on_warning = ignore) config =
  let body =
    `Assoc
      (List.concat
         [
           [ ("config", `Assoc config) ];
           schema_source ?schema ?schema_text ?schema_name ();
           (match bindings with
           | None -> []
           | Some values -> [ ("bindings", `Assoc values) ]);
           flag "env" env;
           flag "template" template;
         ])
  in
  native_load (Yojson.Safe.to_string body) |> read_result ~on_warning

let load_file ?schema ?schema_text ?schema_name ?bindings ?env ?template
    ?on_warning path =
  request ?schema ?schema_text ?schema_name ?bindings ?env ?template ?on_warning
    [ ("path", `String path) ]

let load_text ?format ?name ?schema ?schema_text ?schema_name ?bindings ?env
    ?template ?on_warning text =
  request ?schema ?schema_text ?schema_name ?bindings ?env ?template ?on_warning
    ((("text", `String text) :: optional "format" format) @ optional "name" name)
