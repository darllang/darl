/// Darl loads configurations written in Darl, JSON, TOML, YAML, or KDL,
/// checks them against a Darl schema, and returns them as Dart values with
/// defaults filled in. It calls the darl C library, found at DARL_LIBRARY or
/// by the system's usual library search.
///
/// ```dart
/// final config = darl.loadFile('app.toml', schema: 'app.schema.darl');
/// print(config['port']);
/// ```
library;

import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

/// Where a diagnostic points: a span in a configuration or schema file.
final class Label {
  Label.fromJson(Map<String, Object?> json)
    : file = json['file'] as String,
      line = json['line'] as int,
      column = json['column'] as int,
      endLine = json['end_line'] as int,
      endColumn = json['end_column'] as int,
      message = json['message'] as String?;

  final String file;
  final int line;
  final int column;
  final int endLine;
  final int endColumn;
  final String? message;
}

/// One error or warning, in the shape `darl check-config --format json`
/// prints.
final class Diagnostic {
  Diagnostic.fromJson(Map<String, Object?> json)
    : severity = json['severity'] as String,
      code = json['code'] as String,
      name = json['name'] as String,
      message = json['message'] as String,
      notes = (json['notes'] as List<Object?>).cast<String>(),
      labels = [
        for (final label in json['labels'] as List<Object?>)
          Label.fromJson(label as Map<String, Object?>),
      ];

  final String severity;
  final String code;
  final String name;
  final String message;
  final List<String> notes;
  final List<Label> labels;
}

/// A configuration Darl refused, or a request it could not carry out. The
/// message is the diagnostics as text, as the darl command prints them.
final class DarlException implements Exception {
  DarlException(this.message, this.diagnostics);

  final String message;
  final List<Diagnostic> diagnostics;

  @override
  String toString() => 'DarlException: $message';
}

/// Loads the configuration file at [path].
///
/// The schema is the file at [schema], or [schemaText] named [schemaName],
/// or else the configuration's `#:schema` line. [bindings] fill `${NAME}`
/// holes, [env] reads the environment variables the schema claims, and
/// [template] reads `${...}` in JSON, TOML, YAML, and KDL strings as holes.
Object? loadFile(
  String path, {
  String? schema,
  String? schemaText,
  String? schemaName,
  Map<String, Object?>? bindings,
  bool env = false,
  bool template = false,
  void Function(Diagnostic warning)? onWarning,
}) => _request(
  {'path': path},
  schema: schema,
  schemaText: schemaText,
  schemaName: schemaName,
  bindings: bindings,
  env: env,
  template: template,
  onWarning: onWarning,
);

/// Loads a configuration held as [text], in [format]: `darl`, `json`,
/// `toml`, `yaml`, or `kdl`; [name] is what diagnostics show for it. The
/// other options are those of [loadFile].
Object? loadText(
  String text, {
  String? format,
  String? name,
  String? schema,
  String? schemaText,
  String? schemaName,
  Map<String, Object?>? bindings,
  bool env = false,
  bool template = false,
  void Function(Diagnostic warning)? onWarning,
}) => _request(
  {'text': text, 'format': ?format, 'name': ?name},
  schema: schema,
  schemaText: schemaText,
  schemaName: schemaName,
  bindings: bindings,
  env: env,
  template: template,
  onWarning: onWarning,
);

/// The darl library's version, such as "0.1.0".
String version() => _native.version().toDartString();

Object? _request(
  Map<String, Object?> config, {
  required String? schema,
  required String? schemaText,
  required String? schemaName,
  required Map<String, Object?>? bindings,
  required bool env,
  required bool template,
  required void Function(Diagnostic warning)? onWarning,
}) {
  final body = <String, Object?>{
    'config': config,
    if (schema != null)
      'schema': {'path': schema}
    else if (schemaText != null)
      'schema': {'text': schemaText, 'name': ?schemaName},
    'bindings': ?bindings,
    if (env) 'env': true,
    if (template) 'template': true,
  };
  final result = jsonDecode(_call(jsonEncode(body))) as Map<String, Object?>;
  if (result['ok'] != true) {
    throw DarlException(
      result['error'] as String,
      _diagnostics(result['diagnostics']),
    );
  }
  for (final warning in _diagnostics(result['warnings'])) {
    onWarning?.call(warning);
  }
  return result['value'];
}

List<Diagnostic> _diagnostics(Object? json) => [
  for (final diagnostic in json as List<Object?>)
    Diagnostic.fromJson(diagnostic as Map<String, Object?>),
];

/// Passes the JSON request to the C library and returns its result.
String _call(String request) {
  final requestPointer = request.toNativeUtf8();
  try {
    final result = _native.load(requestPointer);
    try {
      return result.toDartString();
    } finally {
      _native.free(result);
    }
  } finally {
    malloc.free(requestPointer);
  }
}

typedef _LoadC = Pointer<Utf8> Function(Pointer<Utf8>);
typedef _FreeC = Void Function(Pointer<Utf8>);
typedef _FreeDart = void Function(Pointer<Utf8>);
typedef _VersionC = Pointer<Utf8> Function();

/// The C library's three functions, opened on first use.
final _native = _Native(
  DynamicLibrary.open(Platform.environment['DARL_LIBRARY'] ?? _libraryName()),
);

final class _Native {
  _Native(DynamicLibrary library)
    : load = library.lookupFunction<_LoadC, _LoadC>('darl_load'),
      free = library.lookupFunction<_FreeC, _FreeDart>('darl_free'),
      version = library.lookupFunction<_VersionC, _VersionC>('darl_version');

  final _LoadC load;
  final _FreeDart free;
  final _VersionC version;
}

String _libraryName() {
  if (Platform.isMacOS) return 'libdarl.dylib';
  if (Platform.isWindows) return 'darl.dll';
  return 'libdarl.so';
}
