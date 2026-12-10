package Darl::Error;

# A configuration Darl refused, or a request it could not carry out. The
# message is the diagnostics as text, as the darl command prints them; each
# diagnostic is a hash with "severity", "code", "name", "message", "notes",
# and "labels".

use strict;
use warnings;

use overload '""' => sub { $_[0]->message }, fallback => 1;

our $VERSION = '0.0.1';

sub new {
    my ($class, $message, $diagnostics) = @_;
    return bless { message => $message, diagnostics => $diagnostics }, $class;
}

sub message     { return $_[0]{message} }
sub diagnostics { return $_[0]{diagnostics} }

1;
