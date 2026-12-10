<?php

declare(strict_types=1);

namespace Darl;

use FFI;

/**
 * Loads configurations written in Darl, JSON, TOML, YAML, or KDL, checks
 * them against a Darl schema, and returns them as arrays with defaults
 * filled in. It calls the darl C library through FFI, found at
 * DARL_LIBRARY or by the system's usual library search.
 *
 *     $config = Darl::loadFile('app.toml', schema: 'app.schema.darl');
 *     $config['port']; // 8080
 *
 * Every load takes these named arguments: `schema`, the schema's path, or
 * `schemaText` with `schemaName`, the name diagnostics show for it (without
 * either, the configuration's #:schema line or its own types are the
 * schema); `bindings`, hole names to strings, numbers, booleans, or null;
 * `env`, to read the environment variables the schema claims; `template`,
 * to read `${...}` in JSON, TOML, YAML, and KDL strings as holes; and
 * `onWarning`, called with each warning as a Diagnostic.
 */
final class Darl
{
    private const C_API = <<<'C'
        char *darl_load(const char *request);
        void darl_free(char *result);
        const char *darl_version(void);
        C;

    private const LIBRARY_NAMES = ['Darwin' => 'libdarl.dylib', 'Windows' => 'darl.dll'];
    private const DEFAULT_LIBRARY = 'libdarl.so';

    private static ?FFI $native = null;

    /**
     * Loads the configuration file at $path, in the format its extension
     * names.
     *
     * @param array<string, string|int|float|bool|null>|null $bindings
     * @param (callable(Diagnostic): void)|null $onWarning
     * @return array<mixed>
     * @throws DarlException when Darl refuses the configuration
     */
    public static function loadFile(
        string $path,
        ?string $schema = null,
        ?string $schemaText = null,
        ?string $schemaName = null,
        ?array $bindings = null,
        bool $env = false,
        bool $template = false,
        ?callable $onWarning = null,
    ): array {
        $request = self::request(['path' => $path], $schema, $schemaText, $schemaName, $bindings, $env, $template);
        return self::call($request, $onWarning);
    }

    /**
     * Loads a configuration held as text, in $format "darl", "json",
     * "toml", "yaml", or "kdl"; $name is what diagnostics show for it.
     * Without $format, the format is the one $name's extension names, else
     * Darl.
     *
     * @param array<string, string|int|float|bool|null>|null $bindings
     * @param (callable(Diagnostic): void)|null $onWarning
     * @return array<mixed>
     * @throws DarlException when Darl refuses the configuration
     */
    public static function loadText(
        string $text,
        ?string $format = null,
        ?string $name = null,
        ?string $schema = null,
        ?string $schemaText = null,
        ?string $schemaName = null,
        ?array $bindings = null,
        bool $env = false,
        bool $template = false,
        ?callable $onWarning = null,
    ): array {
        $config = self::compact(['text' => $text, 'format' => $format, 'name' => $name]);
        $request = self::request($config, $schema, $schemaText, $schemaName, $bindings, $env, $template);
        return self::call($request, $onWarning);
    }

    /** The darl library's version, such as "0.0.1". */
    public static function version(): string
    {
        return self::native()->darl_version();
    }

    /**
     * @param array<string, string> $config
     * @param array<string, string|int|float|bool|null>|null $bindings
     * @return array<string, mixed>
     */
    private static function request(
        array $config,
        ?string $schema,
        ?string $schemaText,
        ?string $schemaName,
        ?array $bindings,
        bool $env,
        bool $template,
    ): array {
        return self::compact([
            'config' => $config,
            'schema' => match (true) {
                $schema !== null => ['path' => $schema],
                $schemaText !== null => self::compact(['text' => $schemaText, 'name' => $schemaName]),
                default => null,
            },
            // An object even when empty, which a PHP array would not encode as.
            'bindings' => $bindings === null ? null : (object) $bindings,
            'env' => $env ?: null,
            'template' => $template ?: null,
        ]);
    }

    /**
     * Sends the request to the C library and decodes its result.
     *
     * @param array<string, mixed> $request
     * @param (callable(Diagnostic): void)|null $onWarning
     * @return array<mixed>
     */
    private static function call(array $request, ?callable $onWarning): array
    {
        $native = self::native();
        $pointer = $native->darl_load(json_encode($request, JSON_THROW_ON_ERROR | JSON_UNESCAPED_UNICODE));
        try {
            $result = json_decode(FFI::string($pointer), true, flags: JSON_THROW_ON_ERROR);
        } finally {
            $native->darl_free($pointer);
        }

        if (!$result['ok']) {
            throw new DarlException($result['error'], array_map(Diagnostic::fromArray(...), $result['diagnostics']));
        }
        if ($onWarning !== null) {
            foreach ($result['warnings'] as $warning) {
                $onWarning(Diagnostic::fromArray($warning));
            }
        }
        return $result['value'];
    }

    private static function native(): FFI
    {
        return self::$native ??= FFI::cdef(self::C_API, self::libraryPath());
    }

    private static function libraryPath(): string
    {
        $path = getenv('DARL_LIBRARY');
        return $path !== false && $path !== '' ? $path : (self::LIBRARY_NAMES[PHP_OS_FAMILY] ?? self::DEFAULT_LIBRARY);
    }

    /**
     * @param array<string, mixed> $fields
     * @return array<string, mixed>
     */
    private static function compact(array $fields): array
    {
        return array_filter($fields, static fn (mixed $value): bool => $value !== null);
    }
}
