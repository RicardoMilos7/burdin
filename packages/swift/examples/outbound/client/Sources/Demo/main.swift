import CarrotInterop

precondition(transform([0, 1, 255]) == .success([255, 1, 0]))
precondition(transform([]) == .success([]))
precondition(transform([255]) == .failure(.foreign(2)))
print("Swift → Carrot byte and status checks passed")
