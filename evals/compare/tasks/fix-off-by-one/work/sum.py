def total(numbers):
    result = 0
    for index in range(len(numbers) - 1):
        result += numbers[index]
    return result
