package org.darl_lang;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class DarlTest {
  private static final String SCHEMA =
      "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n";

  record Config(int port, String mode) {}

  @Test
  void loadTextFillsDefaults() {
    Map<String, Object> config =
        Darl.loadText("{\"port\": 8080}", "json", DarlOptions.create().schemaText(SCHEMA));
    assertEquals(Map.of("port", 8080, "mode", "safe"), config);
  }

  @Test
  void loadTextDecodesIntoAClass() {
    Config config =
        Darl.loadText("{\"port\": 8080}", "json", Config.class,
            DarlOptions.create().schemaText(SCHEMA));
    assertEquals(new Config(8080, "safe"), config);
  }

  @Test
  void loadTextReportsAViolation() {
    DarlException error = assertThrows(DarlException.class,
        () -> Darl.loadText("port = 70000\n", "toml", DarlOptions.create().schemaText(SCHEMA)));
    Diagnostic first = error.diagnostics().getFirst();
    assertEquals("DRL2001", first.code());
    assertEquals(1, first.labels().getFirst().line());
    assertTrue(error.getMessage().contains("70000"));
  }

  @Test
  void loadFileFollowsTheSchemaLine(@TempDir Path dir) throws IOException {
    Files.writeString(dir.resolve("app.schema.darl"), SCHEMA);
    Path path = dir.resolve("app.darl");
    Files.writeString(path, "#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n");
    assertEquals(Map.of("port", 443, "mode", "fast"), Darl.loadFile(path, DarlOptions.create()));
  }

  @Test
  void bindingsKeepTheirTypes() {
    String holes = "name: String = ${NAME}\ncount: Int = ${COUNT}\n";
    Map<String, Object> config = Darl.loadText("{}", "json",
        DarlOptions.create().schemaText(holes).bindings(Map.of("NAME", "8", "COUNT", 8)));
    assertEquals(Map.of("name", "8", "count", 8), config);
  }

  @Test
  void versionIsSet() {
    assertFalse(Darl.version().isEmpty());
  }
}
