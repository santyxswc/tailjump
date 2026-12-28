/*
 * @file rules.yar
 * @brief Rules that recognize the programs of samples/src by what is in them.
 * @details They are used to show what a scanner finds before and after a program
 *          is unpacked. Each one is about a text or about code of the program, and
 *          not about how it was packed. The last one is the opposite.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 1.0.0
 * @copyright Apache-2.0
 */

rule hello_message
{
    meta:
        description = "The text of hello.c, hello.go, hello.rs and freestanding.c"
    strings:
        $text = "hello from tailjump"
    condition:
        $text
}

rule table_message
{
    meta:
        description = "The text of table.c"
    strings:
        $text = "the table adds up to %u\n"
    condition:
        $text
}

rule table_loop
{
    meta:
        description = "The loop of table.c, which adds up 400,000 bytes"
    strings:
        // movzx edx, byte [rcx+rax]; add rax, 1; add esi, edx; cmp rax, 400000; jne
        $code = { 0F B6 14 01 48 83 C0 01 01 D6 48 3D 80 1A 06 00 75 }
    condition:
        $code
}

rule rounds_constants
{
    meta:
        description = "Two rounds of rounds.h in freestanding.c, by their constants"
    strings:
        // xor edx, 9E3779B9 and, some instructions later, xor eax, 3C6EF372
        $code = { 81 F2 B9 79 37 9E [4-32] 35 72 F3 6E 3C }
    condition:
        $code
}

rule packed_by_upx
{
    meta:
        description = "The mark of UPX, which a changed file does not have"
    strings:
        $mark = "UPX!"
    condition:
        $mark
}
