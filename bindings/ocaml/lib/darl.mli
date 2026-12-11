(** Load configurations written in Darl, JSON, TOML, YAML, or KDL, check them
    against a Darl schema, and get them back as JSON with defaults filled in.

    {[
      match Darl.load_file ~schema:"app.schema.darl" "app.toml" with
      | Ok config -> Yojson.Safe.Util.member "port" config
      | Error error -> failwith error.message
    ]}

    It calls the darl C library, so building needs [libdarl] where the linker
    finds it. *)

type label = {
  file : string;
  line : int;
  column : int;
  end_line : int;
  end_column : int;
  message : string option;
}
(** A place a diagnostic points at, with lines and columns counted from 1. *)

type diagnostic = {
  severity : string;
  code : string;
  name : string;
  message : string;
  notes : string list;
  labels : label list;
}
(** One problem Darl found, pointing at the lines it is about. *)

type error = { message : string; diagnostics : diagnostic list }
(** A configuration Darl refused, or a request it could not carry out. [message]
    is the diagnostics as text, as the darl command prints them. *)

val load_file :
  ?schema:string ->
  ?schema_text:string ->
  ?schema_name:string ->
  ?bindings:(string * Yojson.Safe.t) list ->
  ?env:bool ->
  ?template:bool ->
  ?on_warning:(diagnostic -> unit) ->
  string ->
  (Yojson.Safe.t, error) result
(** [load_file path] loads the configuration file at [path], in the format its
    extension names. Without [~schema] or [~schema_text], the file's [#:schema]
    line or its own types are the schema. [~schema_name] is what diagnostics
    show for [~schema_text]. [~bindings] fills [${NAME}] holes with strings,
    numbers, booleans, or [`Null]. [~env] reads the environment variables the
    schema claims with [@env] and [env_prefix]. [~template] reads [${...}] in
    JSON, TOML, YAML, and KDL strings as holes. [~on_warning] receives each
    warning of a load that succeeds. *)

val load_text :
  ?format:string ->
  ?name:string ->
  ?schema:string ->
  ?schema_text:string ->
  ?schema_name:string ->
  ?bindings:(string * Yojson.Safe.t) list ->
  ?env:bool ->
  ?template:bool ->
  ?on_warning:(diagnostic -> unit) ->
  string ->
  (Yojson.Safe.t, error) result
(** [load_text text] loads a configuration held as text, in [~format]: ["darl"],
    ["json"], ["toml"], ["yaml"], or ["kdl"]; by default, the one [~name]'s
    extension names, else Darl. [~name] is what diagnostics show for it. The
    other arguments are as for {!load_file}. *)

val version : unit -> string
(** The darl library's version, such as ["0.1.0"]. *)
