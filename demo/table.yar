rule prints_the_sum
{
    meta:
        description = "The text that samples/src/table.c prints"
    strings:
        $text = "the table adds up to %u"
    condition:
        uint32(0) == 0x464c457f and $text
}
