import 'dart:io';

import 'package:darl/darl.dart' as darl;
import 'package:test/test.dart';

const schema =
    'port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n';

void main() {
  test('loadText fills defaults', () {
    final config = darl.loadText(
      '{"port": 8080}',
      format: 'json',
      schemaText: schema,
    );
    expect(config, {'port': 8080, 'mode': 'safe'});
  });

  test('loadText reports a violation', () {
    expect(
      () => darl.loadText('port = 70000\n', format: 'toml', schemaText: schema),
      throwsA(
        isA<darl.DarlException>()
            .having((error) => error.diagnostics.first.code, 'code', 'DRL2001')
            .having(
              (error) => error.diagnostics.first.labels.first.line,
              'line',
              1,
            )
            .having((error) => error.message, 'message', contains('70000')),
      ),
    );
  });

  test('loadFile follows the schema line', () {
    final dir = Directory.systemTemp.createTempSync('darl');
    addTearDown(() => dir.deleteSync(recursive: true));
    File('${dir.path}/app.schema.darl').writeAsStringSync(schema);
    final path = '${dir.path}/app.darl';
    File(path).writeAsStringSync(
      '#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n',
    );
    expect(darl.loadFile(path), {'port': 443, 'mode': 'fast'});
  });

  test('bindings keep their types', () {
    const holes =
        r'name: String = ${NAME}'
        '\n'
        r'count: Int = ${COUNT}'
        '\n';
    final config = darl.loadText(
      '{}',
      format: 'json',
      schemaText: holes,
      bindings: {'NAME': '8', 'COUNT': 8},
    );
    expect(config, {'name': '8', 'count': 8});
  });

  test('version is set', () {
    expect(darl.version(), isNotEmpty);
  });
}
