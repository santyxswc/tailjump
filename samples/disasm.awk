# @file disasm.awk
# @brief Compares the listing of tailjump disasm with that of objdump, for one
#        sample, and names every disagreement.
# @details samples/disasm.sh runs it with two files: the listing of tailjump and
#          that of objdump for the same bytes. The normalisation table and the
#          categories are described, entry by entry, in docs/disassembly.md. It
#          prints records separated by tabs:
#            count NAME VALUE           a total of the sample;
#            exception NAME VALUE       how many disagreements a category has;
#            unsupported WHERE MNEMONIC VALUE
#            unnamed WHERE EXPLANATION  a disagreement without a category;
#            reached WHERE EXPLANATION  one that the entry point leads to;
#            operands MNEMONIC TEXTS    operands that differ, with -v operands=1.
#          With -v sections=1 the second file is the output of objdump -d on the
#          whole sample, and only the lines that are in both are counted.
# @author Santiago Caicedo
# @date 2026-12-25
# @since 0.2.0
# @copyright Apache-2.0

# Value of a hexadecimal number of a few digits.
function hex(digits,  i, value) {
    value = 0
    for (i = 1; i <= length(digits); i++)
        value = value * 16 + index("0123456789abcdef", substr(digits, i, 1)) - 1
    return value
}

# Fills a table from a list of pairs: "key value key value".
function fill(table, list,  words, n, i) {
    n = split(list, words, " ")
    for (i = 1; i < n; i += 2) table[words[i]] = words[i + 1]
}

# Splits an encoding: its prefixes go to `prefixes`, each after a space, and the
# rest is returned.
function opcode_of(bytes,  i, byte) {
    prefixes = ""
    for (i = 1; i < length(bytes); i += 2) {
        byte = substr(bytes, i, 2)
        if (byte !~ /^(26|2e|36|3e|4.|64|65|66|67|f0|f2|f3)$/) break
        prefixes = prefixes " " byte
    }
    return substr(bytes, i)
}

function has_prefix(byte) { return index(prefixes, " " byte) > 0 }

# Tells whether a word names a prefix that the encoding really has.
function names_prefix(word,  bits) {
    if (word in prefix_byte) return has_prefix(prefix_byte[word])
    if (word == "data64") return prefixes ~ / 4[89a-f]$/
    if (word !~ /^rex(\.W?R?X?B?)?$/) return 0
    bits = (word ~ /W/) * 8 + (word ~ /R/) * 4 + (word ~ /X/) * 2 + (word ~ /B/)
    return has_prefix("4" substr("0123456789abcdef", bits + 1, 1))
}

# Gives the mnemonic of a text, after the names of its prefixes. What follows
# it goes to `rest`. A text that is only prefixes gives the last one.
function mnemonic_of(text,  word) {
    rest = text
    while (1) {
        word = rest
        sub(/ .*/, "", word)
        if (!sub(/^[^ ]+ +/, "", rest)) rest = ""
        if (rest == "" || !names_prefix(word)) return word
    }
}

# Normalises operands: letter case, spaces, "ptr", a scale of one, a
# displacement of zero, and the comment of objdump.
function plain(text) {
    sub(/ *#.*/, "", text)
    text = tolower(text)
    gsub(/ ptr /, " ", text)
    gsub(/ /, "", text)
    gsub(/\*1/, "", text)
    gsub(/\+0x0\]/, "]", text)
    return text
}

# Tells whether both names mean the same instruction. The table is in
# docs/disassembly.md.
function same_name(ours, theirs, text,  size, wide) {
    if (ours == theirs) return 1
    if (ours == ".byte") return theirs == "(bad)"
    if (ours in alias && alias[ours] == theirs) return 1
    # String instructions: the size is in the name or in the operand.
    size = substr(ours, length(ours))
    if (ours ~ /^(ins|outs|movs|cmps|stos|lods|scas)[bwdq]$/)
        return substr(ours, 1, length(ours) - 1) == theirs && (text ~ ("[ ,]" size_name[size] " PTR"))
    # Names that end in w for the prefix 66.
    wide = prefixes ~ / 4[89a-f]$/
    if (has_prefix("66") && !wide && ours in alias16 && alias16[ours] == theirs) return 1
    if (has_prefix("66") && ours in x87_state && theirs == ours "w") return 1
    return opcode == "90" && ours == "xchg" && theirs == "nop"
}

# Names the category of a disagreement, or returns nothing.
function category(ours, theirs, text, our_size, their_size,  first, second, reg, memory, p0, p1) {
    first = substr(opcode, 1, 2)
    second = substr(opcode, 3, 2)
    reg = int(hex(second) / 8) % 8
    memory = hex(second) < 192

    if (ours == ".byte" && theirs == "(bad)") return "bad_length"
    if (first == "9b" && theirs ~ /^rex/) return "fwait"
    if (only_prefixes && theirs ~ /^rex/) return "rex_alone"
    if (ours == "fwait" && first == "9b") return "fwait"
    if (ours == ".byte") {
        if (opcode == "") return "prefix_alone"
        if (has_prefix("f0") && text ~ /lock/ && !(theirs in lockable && text ~ /\[.*\](,|$)/ && text ~ / [A-Z]+ PTR [^,]*(,|$)/)) return "lock"
        if (first == "d5") return "apx_rex2"
        if (first == "62") {
            p0 = hex(substr(opcode, 3, 2)); p1 = hex(substr(opcode, 5, 2))
            if (int(p0 / 8) % 2 == 1 || int(p1 / 4) % 2 == 0) return "evex_new_bits"
            if (prefixes ~ / (4.|66|f0|f2|f3)/) return "vex_after_prefix"
            return text ~ /bad/ ? "evex_bad" : "evex_unknown"
        }
        if ((first == "c4" || first == "c5") && prefixes ~ / (4.|66|f0|f2|f3)/) return "vex_after_prefix"
        if (first == "8c" && reg > 5 || first == "8e" && (reg > 5 || reg == 1)) return "segment_register"
        if ((opcode ~ /^0f2[02]/) && theirs == "mov") {
            reg = int(hex(substr(opcode, 5, 2)) / 8) % 8
            if (prefixes ~ / 4[4-7c-f]$/) reg += 8
            if (reg != 0 && reg != 2 && reg != 3 && reg != 4 && reg != 8) return "control_register"
        }
        if (opcode == "dbe5") return "x87_undocumented"
        return ""
    }
    if (our_size == their_size && first ~ /^d[9cdef]$/ && !memory && theirs == "(bad)") return "x87_undocumented"
    if (has_prefix("66") && our_size == their_size + 2 && theirs == ours "w" &&
        opcode ~ /^(e8|e9|0f8)/) return "near_branch_66"
    if (opcode ~ /^0f1[ab]/ && ours == "nop" && (theirs ~ /^bnd/ || theirs == "(bad)")) return "mpx"
    if (opcode ~ /^0f(0d|18)/ && (ours ~ /^(nop|prefetch)/) && (theirs ~ /^(nop|prefetch)/ || theirs == "(bad)")) return "prefetch_hint"
    return ""
}

# Follows the direct branches from the entry point through the listing of
# tailjump, and marks the addresses in `reached`.
function follow(entry,  queue, n, at, text, name, target) {
    if (!(entry in our_text)) return
    queue[1] = entry
    n = 1
    while (n > 0) {
        at = queue[n--]
        while (at in our_text && !(at in reached)) {
            reached[at] = 1
            text = our_text[at]
            opcode = opcode_of(our_bytes[at])
            name = mnemonic_of(text)
            if (name == ".byte") break
            if (name ~ /^(j|call|loop)/ && rest ~ /^0x[0-9a-f]+$/) {
                target = substr(rest, 3)
                if (!(target in reached)) queue[++n] = target
            }
            if (name ~ /^(jmp|ret|iret|hlt|ud|int3)/) break
            if (!(at in following)) break
            at = following[at]
        }
    }
}

function where(at) { return sample " " at ": " our_bytes[at] " `" our_text[at] "`" }

BEGIN {
    FS = "\t"
    fill(prefix_byte, "es 26 cs 2e ss 36 ds 3e fs 64 gs 65 data16 66 addr32 67 " \
        "lock f0 repnz f2 repz f3 rep f3 repe f3 repne f2 xacquire f2 xrelease f3 bnd f2 " \
        "notrack 3e hint-taken 3e hint-not-taken 2e")
    size_name["b"] = "BYTE"; size_name["w"] = "WORD"
    size_name["d"] = "DWORD"; size_name["q"] = "QWORD"
    fill(alias, "iretd iret pushfq pushf popfq popf sysexit sysexitd sysret sysretd " \
        "fneni fneni(8087 fndisi fndisi(8087 fnsetpm fnsetpm(287")
    fill(alias16, "ret retw retf retfw iret iretw push pushw pop popw pushf pushfw popf popfw " \
        "leave leavew enter enterw call callw jmp jmpw")
    fill(x87_state, "fnsave 1 frstor 1 fldenv 1 fnstenv 1")
    fill(lockable, "add 1 or 1 adc 1 sbb 1 and 1 sub 1 xor 1 not 1 neg 1 inc 1 dec 1 xchg 1 " \
        "xadd 1 cmpxchg 1 cmpxchg8b 1 cmpxchg16b 1 bts 1 btr 1 btc 1")
}

# The listing of tailjump.
FNR == NR {
    if ($0 ~ /^entry /) { entry = $0; sub(/.*0x/, "", entry) }
    if ($0 !~ /^  0x[0-9a-f]+  ([0-9a-f][0-9a-f] )/) { previous = ""; next }
    line = substr($0, 5)
    at = line
    sub(/ .*/, "", at)
    line = substr(line, length(at) + 3)
    match(line, /^([0-9a-f][0-9a-f] )+/)
    bytes = substr(line, 1, RLENGTH)
    text = substr(line, RLENGTH + 1)
    gsub(/ /, "", bytes)
    our_marked[at] = text ~ /^ *! /
    sub(/^ *(! )? */, "", text)
    our_bytes[at] = bytes
    our_text[at] = text
    if (previous != "") following[previous] = at
    else due[at] = 1
    previous = at
    lines++
    next
}

FNR == 1 && !sections { follow(entry) }

# That of objdump.
/^ *[0-9a-f]+:\t/ {
    at = $1
    gsub(/[ :]/, "", at)
    their_lines++
    if (sections && !(at in our_bytes)) { section_missing++; next }
    if (!(at in our_bytes)) {
        # Both listings leave an address together. They only separate after an
        # instruction to which they give another length.
        if (!apart) print "unnamed\t" sample " " at "\tobjdump starts a line here, and nothing explains it"
        next
    }
    apart = 0
    common++
    met[at] = 1
    bytes = $2
    gsub(/ /, "", bytes)
    text = $3
    our_size = length(our_bytes[at]) / 2
    their_size = length(bytes) / 2
    if (our_size != their_size) apart = 1
    else if (at in following) due[following[at]] = 1

    opcode = opcode_of(our_size > their_size ? our_bytes[at] : bytes)
    ours = mnemonic_of(our_text[at])
    our_rest = rest
    if (rest ~ /^far( |$)/) {
        if (ours == "ret") ours = "retf"
        sub(/^far ?/, "", our_rest)
    }
    if (our_text[at] ~ /data64 ret far/) ours = "retfq"
    if (opcode ~ /^(c4|c5)/) sub(/^\{vex\} */, "", text)
    theirs = mnemonic_of(text)
    their_rest = rest
    if (theirs == "movabs") theirs = "mov"
    if (text ~ /\(bad\)/) theirs = "(bad)"
    only_prefixes = bytes ~ /^((26|2e|36|3e|4.|64|65|66|67|f0|f2|f3))+$/

    if (sections) {
        if (our_size == their_size && same_name(ours, theirs, text)) section_same++
        else section_other++
        next
    }
    if (our_size == their_size && same_name(ours, theirs, text)) {
        agreed++
        if (ours == ".byte") next
        instructions++
        if (plain(our_rest) == plain(their_rest)) same_operands++
        else if (operands) print "operands\t" ours "\t" our_text[at] " | " text
        next
    }
    name = category(ours, theirs, text, our_size, their_size)
    if (name == "") {
        print "unnamed\t" where(at) "\t" bytes " `" text "`"
        next
    }
    exceptions[name]++
    if (at in reached) print "reached\t" where(at) "\t" name ", " bytes " `" text "`"
}

END {
    if (sections) {
        print "count\tsection_lines\t" their_lines + 0
        print "count\tsection_same\t" section_same + 0
        print "count\tsection_other\t" section_other + 0
        print "count\tsection_missing\t" section_missing + 0
        exit
    }
    # Where a range starts, and after an instruction of the same length, both
    # listings have a line.
    for (at in due)
        if (!(at in met)) print "unnamed\t" where(at) "\tobjdump has no line here, and nothing explains it"
    for (at in our_text) {
        if (our_text[at] ~ /^\.byte/) { undecodable++; continue }
        valid++
        if (our_marked[at]) marked++
        if (!(at in reached)) continue
        reached_valid++
        opcode = opcode_of(our_bytes[at])
        if (our_marked[at]) { reached_marked++; missing[mnemonic_of(our_text[at])]++ }
    }
    print "count\tlines\t" lines + 0
    print "count\ttheir_lines\t" their_lines + 0
    print "count\tcommon\t" common + 0
    print "count\tagreed\t" agreed + 0
    print "count\tcompared\t" instructions + 0
    print "count\tsame_operands\t" same_operands + 0
    print "count\tvalid\t" valid + 0
    print "count\tmarked\t" marked + 0
    print "count\treached\t" reached_valid + 0
    print "count\treached_marked\t" reached_marked + 0
    for (name in exceptions) print "exception\t" name "\t" exceptions[name]
    for (name in missing) print "unsupported\treached\t" name "\t" missing[name]
}
