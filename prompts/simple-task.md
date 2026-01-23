# Simple Task

Add a function `calculate_average` to `src/math.rs` that takes a slice of f64 and returns the average.

## Requirements

- Handle empty slices by returning 0.0
- Add unit tests for the function
- Run tests to verify the implementation

## Expected Behavior

```rust
calculate_average(&[1.0, 2.0, 3.0]) // returns 2.0
calculate_average(&[]) // returns 0.0
calculate_average(&[5.0]) // returns 5.0
```
