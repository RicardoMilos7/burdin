
## Check the core API documentation

From the repository root, render the public API and check the core re-exports:

```sh
carrot doc packages/radish --output-format json --out radish-api.json
python3 tests/check_radish_core_docs.py radish-api.json
carrot doc packages/radish --out radish-api
```

The check protects descriptions and example blocks on the core application,
effect, driver, input, calendar, close guard and notice pages. It does not
measure completeness of every public item. Compile and run the examples with
`carrot test packages/radish --doc`, or add a filter such as `app.Source`
to run an individual API example.
