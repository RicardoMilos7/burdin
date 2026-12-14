# Official-package fixtures

Stand-ins for the real official packages (`packages/`), so `carrot_test_driver check_packages` does not depend on them: it points
`CARROT_PACKAGES` here (spec/packages.md, PKG16). `shout` depends on `mark`, both with `name = true`.
