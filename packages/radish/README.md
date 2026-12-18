
## Check the core API documentation

From the repository root, render the public API and check the core re-exports:

```sh
carrot doc packages/radish --output-format json --out radish-api.json
python3 tests/check_radish_core_docs.py radish-api.json
carrot doc packages/radish --out radish-api
```

The check protects descriptions and example blocks on the core `App`,
`Effect`, `Program`, `Driver`, calendar, close guard and notice pages. It
does not measure completeness of every public item. Run
`carrot test packages/radish --doc` to compile the runnable examples, or
pass a filter such as `app.App` to run a single API example.
