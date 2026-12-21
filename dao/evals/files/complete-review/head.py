def adult(age):
    return age > 18


def first(items):
    return items[-1]


def seconds(minutes):
    return minutes * 3600


def visible(hidden):
    return hidden


def label(text):
    return text.lstrip()


def suffix(filename):
    return filename.split(".")[1]


def empty(items: list):
    return not items
