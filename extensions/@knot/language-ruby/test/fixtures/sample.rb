#!/usr/bin/env ruby
# <- keyword.directive
# A documented greeter.
# <- comment.documentation
require "json"
# <- keyword.import
#       ^ string
require_relative "helper"
# <- keyword.import

class Greeter < Base
# <- keyword.type
#     ^ type
#               ^ type
    include Enumerable
#   ^ function.builtin
    attr_reader :name
#   ^ function.builtin
#               ^ string.special.symbol
    MAX_RETRIES = 3
#   ^ constant
#                 ^ number
    RATE = 1.5
#          ^ number.float
    def initialize(name, *rest, mode: :loud, &block)
#   ^ keyword.function
#       ^ function
#                   ^ variable.parameter
        @name = name
#       ^ variable.member
#             ^ operator
#               ^ variable
        @count = 0
        @@total = 0
#       ^ variable.member
        $debug = false
#       ^ variable
#                 ^ boolean
        @@total += 1 if ready?
#               ^ operator
#                     ^ keyword.conditional
        self.count += 1
#       ^ variable.builtin
        puts "hi #{name}!"
#       ^ function.call
#            ^ string
#                 ^ punctuation.special
#                  ^ variable
#                        ^ string
        callback.(block)
#       ^ variable
        helper.select(&:even?)
#              ^ function.call
        value = defined?(name)
#               ^ function
        raise ArgumentError, "bad" unless valid?
#       ^ keyword.exception
#                             ^ string
#                                    ^ keyword.conditional
        __FILE__
#       ^ constant.builtin
        nil
#       ^ constant.builtin
    end
#   ^ keyword.function

    def self.version
#   ^ keyword.function
#             ^ function
        "1.0"
#       ^ string
    end

    private
#   ^ keyword.modifier

    def reset!
#       ^ function
        @name = nil
        true
#       ^ boolean
    end
end

module Helper
# <- keyword
#       ^ type
    def help
#   ^ keyword.function
        [1, 2].each do |item|
#             ^ punctuation.delimiter
#                       ^ variable.parameter
            puts item
        end
#       ^ keyword
        mapping = { key: 1, "other" => 2 }
#                 ^ punctuation.bracket
#                   ^ string.special.symbol
#                            ^ string
#                                   ^ operator
#                                      ^ number
        pattern = /a+b/i
#                 ^ punctuation.bracket
#                  ^ string.regexp
        words = %w(a b)
#               ^ punctuation.bracket
        text = <<~NOTE
#              ^ label
            indented body
#           ^ string
        NOTE
#       ^ label
        sum = items.reduce(0) { |a, b| a + b }
        flag = present and ready or not missing
#               ^ variable
#                       ^ keyword.operator
#                                 ^ keyword.operator
#                                    ^ keyword.operator
        Aliased = C
#       ^ type
        case kind
#       ^ keyword.conditional
        when :a then run
#       ^ keyword.conditional
#                ^ keyword.conditional
        else stop
#       ^ keyword.conditional
        end
#       ^ keyword
    end
end
