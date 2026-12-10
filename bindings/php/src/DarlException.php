<?php

declare(strict_types=1);

namespace Darl;

use RuntimeException;

/**
 * A configuration Darl refused, or a request it could not carry out. The
 * message is the diagnostics as text, as the darl command prints them.
 */
final class DarlException extends RuntimeException
{
    /** @param list<Diagnostic> $diagnostics */
    public function __construct(string $message, private readonly array $diagnostics)
    {
        parent::__construct($message);
    }

    /** @return list<Diagnostic> every diagnostic, the first being the first error */
    public function getDiagnostics(): array
    {
        return $this->diagnostics;
    }
}
