# Refactor Task

Scenario: {{scenario_name}} | Run #{{run_number}}

Refactor the `Calculator` struct in `src/calculator.rs` to improve its design and add new functionality.

## Current State

The Calculator struct has basic arithmetic methods that need improvement.

## Requirements

1. **Add Error Handling**: Convert methods to return `Result<f64, String>` instead of panicking
2. **Add New Operations**:
   - `power(base: f64, exponent: f64) -> Result<f64, String>` - Calculate power
   - `sqrt(n: f64) -> Result<f64, String>` - Calculate square root (error for negative numbers)
3. **Add History**: Track the last 10 operations with their results
4. **Add Unit Tests**: Cover all methods including edge cases

## Testing

After implementing, run `cargo test` to verify all tests pass.

## Notes

- Workspace: {{workspace}}
- Focus on clean, idiomatic Rust code
- Use proper error handling patterns
