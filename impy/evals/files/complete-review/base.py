def adult(age):
    return age >= 18


def first(items):
    return items[0]


def seconds(minutes):
    return minutes * 60


def visible(hidden):
    return not hidden


def label(text):
    return text.strip()


def suffix(filename):
    return filename.split(".")[-1]


def empty(items: list):
    return len(items) == 0
