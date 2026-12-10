use strict;
use warnings;

use ExtUtils::MakeMaker;

WriteMakefile(
    NAME             => 'Darl',
    VERSION_FROM     => 'lib/Darl.pm',
    ABSTRACT         => 'Load configurations checked against a Darl schema',
    LICENSE          => 'mit',
    MIN_PERL_VERSION => '5.010',
    PREREQ_PM        => {
        'FFI::CheckLib' => '0.06',
        'FFI::Platypus' => '2.00',
        'JSON::PP'      => '2.27',
    },
    TEST_REQUIRES => { 'Test::More' => '0.88' },
    META_MERGE    => {
        'meta-spec' => { version => 2 },
        license     => ['mit', 'apache_2_0'],
        resources   => {
            repository => {
                type => 'git',
                url  => 'https://github.com/darllang/darl.git',
                web  => 'https://github.com/darllang/darl',
            },
        },
    },
);
