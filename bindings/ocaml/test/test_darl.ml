(* Each test raises on failure; the runner names the failing test. *)

let schema =
  "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"

(* ======================================================================= *)
(* Helpers                                                                  *)
(* ======================================================================= *)

let expect_ok = function
  | Ok value -> value
  | Error (error : Darl.error) -> failwith ("unexpected error: " ^ error.message)

let expect_json expected actual =
  if not (Yojson.Safe.equal expected actual) then
    failwith
      (Printf.sprintf "want %s, got %s"
         (Yojson.Safe.to_string expected)
         (Yojson.Safe.to_string actual))

let with_temp_dir f =
  let dir = Filename.temp_dir "darl-" "" in
  Fun.protect
    ~finally:(fun () ->
      Sys.readdir dir
      |> Array.iter (fun file -> Sys.remove (Filename.concat dir file));
      Sys.rmdir dir)
    (fun () -> f dir)

let write path text =
  Out_channel.with_open_text path (fun channel ->
      Out_channel.output_string channel text)

(* ======================================================================= *)
(* Tests                                                                    *)
(* ======================================================================= *)

let load_text_fills_defaults () =
  Darl.load_text ~format:"json" ~schema_text:schema {|{"port": 8080}|}
  |> expect_ok
  |> expect_json (`Assoc [ ("port", `Int 8080); ("mode", `String "safe") ])

let load_text_reports_a_violation () =
  match Darl.load_text ~format:"toml" ~schema_text:schema "port = 70000\n" with
  | Ok _ -> failwith "want an error"
  | Error error -> (
      match error.diagnostics with
      | { code = "DRL2001"; labels = { line = 1; _ } :: _; _ } :: _ ->
          let contains_value =
            String.split_on_char ' ' error.message
            |> List.exists (fun word -> String.starts_with ~prefix:"70000" word)
          in
          if not contains_value then failwith ("message: " ^ error.message)
      | _ -> failwith ("diagnostics: " ^ error.message))

let load_file_follows_the_schema_line () =
  with_temp_dir (fun dir ->
      write (Filename.concat dir "app.schema.darl") schema;
      let path = Filename.concat dir "app.darl" in
      write path "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n";
      Darl.load_file path |> expect_ok
      |> expect_json (`Assoc [ ("port", `Int 443); ("mode", `String "fast") ]))

let bindings_keep_their_types () =
  let holes = "name: String = ${NAME}\ncount: Int = ${COUNT}\n" in
  Darl.load_text ~format:"json" ~schema_text:holes
    ~bindings:[ ("NAME", `String "8"); ("COUNT", `Int 8) ]
    "{}"
  |> expect_ok
  |> expect_json (`Assoc [ ("name", `String "8"); ("count", `Int 8) ])

let version_is_set () = if Darl.version () = "" then failwith "empty version"

let () =
  [
    ("load_text fills defaults", load_text_fills_defaults);
    ("load_text reports a violation", load_text_reports_a_violation);
    ("load_file follows the schema line", load_file_follows_the_schema_line);
    ("bindings keep their types", bindings_keep_their_types);
    ("version is set", version_is_set);
  ]
  |> List.iter (fun (name, test) ->
         (try test ()
          with Failure reason ->
            Printf.eprintf "FAIL %s: %s\n" name reason;
            exit 1);
         Printf.printf "ok %s\n" name)
