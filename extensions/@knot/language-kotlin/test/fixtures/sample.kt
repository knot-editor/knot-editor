@file:JvmName("Greeter")
// <- attribute
// ^ attribute
//     ^ attribute
//             ^ string
package com.example
// <- keyword
//      ^ module
import kotlin.math.max
// <- keyword.import
//      ^ variable
//                   ^ function
import foo.Bar as Baz
// <- keyword.import
//      ^ variable
//           ^ type
//                  ^ type.definition

/** A documented greeter. */
// <- comment.documentation
open class Base
// <- keyword.modifier
//         ^ type
class Greeter(val name: String) : Base() {
// <- keyword.type
//    ^ type
//                ^ variable.member
//                      ^ type.builtin
//                              ^ punctuation.delimiter
//                                ^ constructor
//                                       ^ punctuation.bracket
    companion object {
//  ^ keyword
        const val MAX = 3
//      ^ keyword.modifier
//            ^ keyword
//                ^ constant
//                      ^ number

        fun create(name: String): Greeter = Greeter(name)
//      ^ keyword.function
//          ^ function
//                 ^ variable.parameter
//                                ^ type
//                                        ^ operator
//                                          ^ function.call
//                                                     ^ variable
    }

    private var count: Int = 0
//  ^ keyword.modifier
//          ^ keyword
//              ^ variable
//                     ^ type.builtin
//                         ^ operator
//                           ^ number

    fun greet(greeting: String = "hi"): String {
//  ^ keyword.function
//      ^ function
//            ^ variable.parameter
//                               ^ string
//                                      ^ type.builtin
        val message = "$greeting, $name!"
//      ^ keyword
//          ^ variable
//                    ^ string
//                     ^ string
//                              ^ string
//                      ^ variable
//                               ^ string
//                                 ^ variable
        val full = "hi ${name}!"
//                 ^ string
//                     ^ punctuation.special
//                       ^ variable
//                           ^ punctuation.special
//                             ^ string
        if (count > 0) {
//      ^ keyword.conditional
//          ^ variable
//                ^ operator
//                  ^ number
            count += 1
//                ^ operator
//                   ^ number
        } else {
//        ^ keyword.conditional
            reset()
//          ^ function.call
        }
        when (name) {
//      ^ keyword.conditional
//            ^ variable
            "a" -> run("x")
//          ^ string
//              ^ operator
//                 ^ function.builtin
//                     ^ string
            else -> run("other")
//          ^ keyword.conditional
//                  ^ function.builtin
        }
        for (i in 0..3) {
//      ^ keyword.repeat
//           ^ variable
//             ^ operator
//                ^ number
//                 ^ operator
//                   ^ number
            println(i)
//          ^ function.builtin
//                  ^ variable
        }
        try {
//      ^ keyword.exception
            risky()
//          ^ function.call
        } catch (e: Exception) {
//        ^ keyword.exception
//               ^ variable
//                  ^ type
            throw e
//          ^ keyword.exception
//                ^ variable
        } finally {
//        ^ keyword.exception
            cleanup()
//          ^ function.call
        }
        val doubled = numbers.map { it * 2 }
//      ^ keyword
//                  ^ operator
//                            ^ function.call
//                                  ^ variable.builtin
//                                     ^ operator
//                                       ^ number
        val pattern = Regex("[a-z]+")
//          ^ variable
//                    ^ function.call
//                           ^ string.regexp
        val text: String? = null
//                ^ type.builtin
//                      ^ punctuation.special
//              ^ punctuation.delimiter
//                        ^ operator
//                             ^ constant.builtin
        val first = text ?: "none"
//                    ^ variable
//                       ^ operator
//                            ^ string
        if (user is Greeter) {
//          ^ variable
//               ^ operator
//                  ^ type
            this.name = user as Greeter
//          ^ variable.builtin
//              ^ punctuation.delimiter
//               ^ variable.member
//                    ^ operator
//                         ^ variable
//                            ^ operator
//                               ^ type
        }
    }

    suspend fun load(): String = fetch()
//  ^ keyword.coroutine
//          ^ keyword.function
//              ^ function
//                         ^ type.builtin
//                             ^ operator
//                               ^ function.call

    @Deprecated("use load")
//  ^ attribute
//   ^ attribute
//              ^ string
    val doc = """
//            ^ string
            Hello $who!
            """
//          ^ string

    var label: String = "x"
        get() = field
//      ^ function.builtin
//              ^ variable.builtin
}

data class User(val id: Int)
// <- keyword.modifier

class Point(val x: Int, val y: Int) {
    constructor() : this(0, 0) {
//  ^ constructor
//                ^ punctuation.delimiter
//                  ^ variable.builtin
        TODO("secondary")
//        ^ function.builtin
//             ^ string
    }
}

enum class Color {
// <- keyword.type
//         ^ type
    RED,
//  ^ constant
    GREEN
//  ^ constant
}

typealias Name = String
// <- keyword
//         ^ type.definition
//             ^ operator
//                  ^ type.builtin

object Single {
// <- keyword.type
//      ^ type
    fun id(): Int = 1
//  ^ keyword.function
//      ^ function
//            ^ type.builtin
//                ^ operator
//                  ^ number
}

interface Service {
    fun run()
}
