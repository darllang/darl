<?php

declare(strict_types=1);

namespace Darl;

/**
 * A problem Darl found: an error that refused the configuration, or a
 * warning it reported without refusing it. $severity is "error" or
 * "warning", $code is such as "DRL2001", and $name is the code's name, such
 * as "constraint-violated".
 */
final readonly class Diagnostic
{
    /**
     * @param list<string> $notes
     * @param list<Label> $labels
     */
    public function __construct(
        public string $severity,
        public string $code,
        public string $name,
        public string $message,
        public array $notes,
        public array $labels,
    ) {
    }

    /** @param array<string, mixed> $diagnostic one diagnostic of a result */
    public static function fromArray(array $diagnostic): self
    {
        return new self(
            $diagnostic['severity'],
            $diagnostic['code'],
            $diagnostic['name'],
            $diagnostic['message'],
            $diagnostic['notes'],
            array_map(Label::fromArray(...), $diagnostic['labels']),
        );
    }
}
