# speedcor
A collection of SpeedCo algorithms and routines.

## Floating Point

The IBM 701 had no dedicated floating point hardware or operations, so SpeedCo
implemented them in software. This must have been one of the great selling
points of SpeedCo: implementing a floating point system is not for the feint of
heart - SpeedCo programmers need not do it themselves.

The original source code for SpeedCo would provide the real implementation, but
so far that source code is missing to us. However, the [SpeedCo
manual](https://archive.computerhistory.org/resources/access/text/2018/02/102678975-05-01-acc.pdf)
provides the internal FP representation as well as full descriptions of the
addition, subtraction, multiplication and division instructions. With this
information it should be possible to reconstruct a (mostly) faithful SpeedCo
floating point implementation, which could then be used to construct more
historically accurate implementations of SpeedCo as it would have been on the
701. Early programming languages were closely tied to the machines they were
available on - and SpeedCo predates IEEE 754 Floating Point by several decades!

<img width="1174" height="523" alt="float" src="https://github.com/user-attachments/assets/829255e1-321d-4547-b086-f41f03520513" />


The source code in [src/float.rs](src/float.rs) attempts to re-create these
implementations. All functions and tests use pure integer arithmetic, there
should not be a single Rust floating point created at any point. The underlying
data types have been constructed to have the same constraints as would have
been present on the 701. See the [src/mem.rs](src/mem.rs) `Word72`
implementation of the SpeedCo word. The 'AC' and 'MQ' registers from the 701
are also emulated, inline, in the `IntermediateFloat` implementation (these
were used to contain overflow from certain operations).

The `checked_add`, `checked_sub`, `checked_mul` and `checked_div` are fairly
unambiguous and contain the descriptions from the original manual inline.

`from_decimal` is where things become cloudy. Luckily the manual gives us some
hints here, and even a test case. We can also utilize the existing
`checked_div` and `checked_mul` implementations, however everything else is a
guess. We at least pass the decimal 1.0 representation as described in the
manual:

> For example, the floating-decimal number with fractional part +.1 and exponent
part +1 (which is a floating-decimal representation of the integer 1) happens
to result in the stored binary number 1 + 2^-34."

```rust
#[test]
fn test_decimal_one() {
    let one = decimal("1");
    assert_eq!(one.fraction(), 1 + (1 << 34));
}
```

All implementation is currently in the tests. There is no usable library or
program as of this time provided with this source code.
