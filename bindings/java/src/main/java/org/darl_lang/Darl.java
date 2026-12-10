package org.darl_lang;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.DeserializationFeature;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SymbolLookup;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandle;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;

/**
 * Loads configurations written in Darl, JSON, TOML, YAML, or KDL, checks them against a Darl
 * schema, and returns them with defaults filled in, as maps or as your own classes.
 *
 * <pre>{@code
 * Map<String, Object> config = Darl.loadFile(Path.of("app.toml"),
 *     DarlOptions.create().schema(Path.of("app.schema.darl")));
 * AppConfig typed = Darl.loadFile(Path.of("app.toml"), AppConfig.class, DarlOptions.create());
 * }</pre>
 *
 * <p>It calls the darl C library, found at {@code DARL_LIBRARY} or by the system's usual library
 * search. Run with {@code --enable-native-access=ALL-UNNAMED} to allow it.
 */
public final class Darl {
  private static final String LIBRARY_VARIABLE = "DARL_LIBRARY";
  private static final TypeReference<Map<String, Object>> MAP = new TypeReference<>() {};
  private static final TypeReference<List<Diagnostic>> DIAGNOSTICS = new TypeReference<>() {};

  // Unknown keys are skipped, as Go's encoding/json does, so a class can hold a subset of the
  // configuration.
  private static final ObjectMapper JSON =
      new ObjectMapper().disable(DeserializationFeature.FAIL_ON_UNKNOWN_PROPERTIES);

  private Darl() {}

  /** Loads the configuration file at {@code path}, in the format its extension names. */
  public static Map<String, Object> loadFile(Path path, DarlOptions options) {
    return JSON.convertValue(request(fileSource(path), options), MAP);
  }

  /** Loads the configuration file at {@code path} and decodes it into {@code type}. */
  public static <T> T loadFile(Path path, Class<T> type, DarlOptions options) {
    return JSON.convertValue(request(fileSource(path), options), type);
  }

  /**
   * Loads a configuration held as text, in {@code format}: "darl", "json", "toml", "yaml", or
   * "kdl".
   */
  public static Map<String, Object> loadText(String text, String format, DarlOptions options) {
    return JSON.convertValue(request(textSource(text, format, options), options), MAP);
  }

  /** Loads a configuration held as text and decodes it into {@code type}. */
  public static <T> T loadText(String text, String format, Class<T> type, DarlOptions options) {
    return JSON.convertValue(request(textSource(text, format, options), options), type);
  }

  /** The darl library's version, such as "0.0.1". */
  public static String version() {
    try {
      MemorySegment version = (MemorySegment) Native.VERSION.invokeExact();
      return version.reinterpret(Long.MAX_VALUE).getString(0);
    } catch (Throwable error) {
      throw new IllegalStateException("darl: calling darl_version", error);
    }
  }

  private static ObjectNode fileSource(Path path) {
    return JSON.createObjectNode().put("path", path.toString());
  }

  private static ObjectNode textSource(String text, String format, DarlOptions options) {
    ObjectNode source = JSON.createObjectNode().put("text", text).put("format", format);
    if (options.name() != null) {
      source.put("name", options.name());
    }
    return source;
  }

  private static JsonNode request(ObjectNode config, DarlOptions options) {
    ObjectNode body = JSON.createObjectNode();
    body.set("config", config);
    if (options.schema() != null) {
      body.putObject("schema").put("path", options.schema().toString());
    } else if (options.schemaText() != null) {
      ObjectNode schema = body.putObject("schema").put("text", options.schemaText());
      if (options.schemaName() != null) {
        schema.put("name", options.schemaName());
      }
    }
    if (options.bindings() != null) {
      body.set("bindings", JSON.valueToTree(options.bindings()));
    }
    if (options.readsEnv()) {
      body.put("env", true);
    }
    if (options.readsTemplate()) {
      body.put("template", true);
    }
    JsonNode result;
    try {
      result = JSON.readTree(call(JSON.writeValueAsString(body)));
    } catch (JsonProcessingException error) {
      throw new IllegalStateException("darl: reading the result", error);
    }
    if (!result.path("ok").asBoolean()) {
      throw new DarlException(
          result.path("error").asText(), JSON.convertValue(result.get("diagnostics"), DIAGNOSTICS));
    }
    if (options.onWarning() != null) {
      JSON.convertValue(result.get("warnings"), DIAGNOSTICS).forEach(options.onWarning());
    }
    return result.get("value");
  }

  /** Passes the JSON request to the C library and returns its result. */
  private static String call(String requestJson) {
    try (Arena arena = Arena.ofConfined()) {
      MemorySegment result = (MemorySegment) Native.LOAD.invokeExact(arena.allocateFrom(requestJson));
      try {
        return result.reinterpret(Long.MAX_VALUE).getString(0);
      } finally {
        Native.FREE.invokeExact(result);
      }
    } catch (Throwable error) {
      throw new IllegalStateException("darl: calling darl_load", error);
    }
  }

  /** The C library's functions, looked up on first use. */
  private static final class Native {
    static final MethodHandle LOAD;
    static final MethodHandle FREE;
    static final MethodHandle VERSION;

    static {
      String override = System.getenv(LIBRARY_VARIABLE);
      String library = override != null ? override : System.mapLibraryName("darl");
      SymbolLookup symbols = SymbolLookup.libraryLookup(library, Arena.global());
      Linker linker = Linker.nativeLinker();
      LOAD = linker.downcallHandle(
          symbols.find("darl_load").orElseThrow(),
          FunctionDescriptor.of(ValueLayout.ADDRESS, ValueLayout.ADDRESS));
      FREE = linker.downcallHandle(
          symbols.find("darl_free").orElseThrow(), FunctionDescriptor.ofVoid(ValueLayout.ADDRESS));
      VERSION = linker.downcallHandle(
          symbols.find("darl_version").orElseThrow(), FunctionDescriptor.of(ValueLayout.ADDRESS));
    }
  }
}
