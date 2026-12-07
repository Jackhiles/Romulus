/* vita-elf-create appends its module tables (a few KB) right after the code segment
 * and fails if the data segment starts closer than that. The linker only aligns the
 * data segment to the next page, so the gap depends on the code's size. Skipping
 * 8 KB of address space here, before that alignment, guarantees the room. */
SECTIONS
{
  . = . + 0x2000;
}
INSERT AFTER .eh_frame;
