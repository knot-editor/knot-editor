# Build the project.
# <- comment
CC := gcc
# <- constant.builtin
#  ^ operator
objs = main.o util.o
# <- constant
include config.mk
# <- keyword.import
ifeq ($(DEBUG),1)
# <- keyword.conditional
endif
# <- keyword.conditional
all: $(objs)
# <- constant.macro
#  ^ punctuation.delimiter
	$(CC) -o app $(objs)
#^ punctuation.special
# ^ punctuation.bracket
#  ^ constant.builtin
$(info built)
# <- punctuation.special
#  ^ keyword.exception
check:
	if test -f app; then echo ok; fi
#^ keyword.conditional
