000000000040120e <ask>:
  40120e:	push   rbp
  40120f:	mov    rbp,rsp
  401212:	sub    rsp,0x10
  401216:	mov    DWORD PTR [rbp-0x4],edi
  401219:	mov    eax,DWORD PTR [rip+0x34305]        # 435524 <quiet>
  40121f:	test   eax,eax
  401221:	jne    40123c <ask+0x2e>
  401223:	mov    eax,DWORD PTR [rbp-0x4]
  401226:	mov    esi,eax
  401228:	lea    rax,[rip+0x2cdf9]        # 42e028 <answers+0x8>
  40122f:	mov    rdi,rax
  401232:	mov    eax,0x0
  401237:	call   401040 <printf@plt>
  40123c:	mov    eax,DWORD PTR [rip+0x342de]        # 435520 <asked>
  401242:	lea    edx,[rax+0x1]
  401245:	mov    DWORD PTR [rip+0x342d5],edx        # 435520 <asked>
  40124b:	cdqe
  40124d:	lea    rdx,[rax*4+0x0]
  401255:	lea    rax,[rip+0x2cdc4]        # 42e020 <answers>
  40125c:	mov    eax,DWORD PTR [rdx+rax*1]
  40125f:	leave
  401260:	ret

0000000000401261 <tell>:
  401261:	push   rbp
  401262:	mov    rbp,rsp
  401265:	sub    rsp,0x10
  401269:	mov    DWORD PTR [rbp-0x4],edi
  40126c:	mov    DWORD PTR [rbp-0x8],esi
  40126f:	mov    eax,DWORD PTR [rip+0x342af]        # 435524 <quiet>
  401275:	test   eax,eax
  401277:	jne    401295 <tell+0x34>
  401279:	mov    edx,DWORD PTR [rbp-0x8]
  40127c:	mov    eax,DWORD PTR [rbp-0x4]
  40127f:	mov    esi,eax
  401281:	lea    rax,[rip+0x2cda8]        # 42e030 <answers+0x10>
  401288:	mov    rdi,rax
  40128b:	mov    eax,0x0
  401290:	call   401040 <printf@plt>
  401295:	nop
  401296:	leave
  401297:	ret

000000000042cc30 <add>:
  42cc30:	lea    eax,[rdi+rsi*1]
  42cc33:	ret
  42cc34:	nop
  42cc35:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042cc40 <twice_plus>:
  42cc40:	lea    eax,[rdi+rdi*1+0x7]
  42cc44:	ret
  42cc45:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042cc50 <mix>:
  42cc50:	mov    eax,edi
  42cc52:	xor    edi,esi
  42cc54:	mov    edx,edi
  42cc56:	shr    eax,0x3
  42cc59:	shl    edx,0x5
  42cc5c:	lea    eax,[rsi+rax*1+0x1]
  42cc60:	sub    edx,edi
  42cc62:	add    eax,edx
  42cc64:	ret
  42cc65:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042cc70 <absolute>:
  42cc70:	mov    eax,edi
  42cc72:	neg    eax
  42cc74:	cmovs  eax,edi
  42cc77:	ret
  42cc78:	nop    DWORD PTR [rax+rax*1+0x0]

000000000042cc80 <maximum>:
  42cc80:	cmp    esi,edi
  42cc82:	mov    eax,edi
  42cc84:	cmovge eax,esi
  42cc87:	ret
  42cc88:	nop    DWORD PTR [rax+rax*1+0x0]

000000000042cc90 <clamp>:
  42cc90:	cmp    edi,esi
  42cc92:	mov    eax,edx
  42cc94:	cmovl  edi,esi
  42cc97:	cmp    edi,edx
  42cc99:	cmovle eax,edi
  42cc9c:	ret
  42cc9d:	nop    DWORD PTR [rax]

000000000042cca0 <tenth>:
  42cca0:	movsxd rax,edi
  42cca3:	sar    edi,0x1f
  42cca6:	imul   rax,rax,0x66666667
  42ccad:	sar    rax,0x22
  42ccb1:	sub    eax,edi
  42ccb3:	ret
  42ccb4:	nop
  42ccb5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042ccc0 <unsigned_tenth>:
  42ccc0:	mov    eax,edi
  42ccc2:	mov    edx,0xcccccccd
  42ccc7:	imul   rax,rdx
  42cccb:	shr    rax,0x23
  42cccf:	ret

000000000042ccd0 <last_digit>:
  42ccd0:	movsxd rax,edi
  42ccd3:	mov    edx,edi
  42ccd5:	imul   rax,rax,0x66666667
  42ccdc:	sar    edx,0x1f
  42ccdf:	sar    rax,0x22
  42cce3:	sub    eax,edx
  42cce5:	lea    edx,[rax+rax*4]
  42cce8:	mov    eax,edi
  42ccea:	add    edx,edx
  42ccec:	sub    eax,edx
  42ccee:	ret
  42ccef:	nop

000000000042ccf0 <quotient>:
  42ccf0:	mov    eax,edi
  42ccf2:	cdq
  42ccf3:	idiv   esi
  42ccf5:	ret
  42ccf6:	cs nop WORD PTR [rax+rax*1+0x0]

000000000042cd00 <remainder_of>:
  42cd00:	mov    rax,rdi
  42cd03:	xor    edx,edx
  42cd05:	div    rsi
  42cd08:	mov    rax,rdx
  42cd0b:	ret
  42cd0c:	nop    DWORD PTR [rax+0x0]

000000000042cd10 <eighth>:
  42cd10:	test   edi,edi
  42cd12:	lea    eax,[rdi+0x7]
  42cd15:	cmovns eax,edi
  42cd18:	sar    eax,0x3
  42cd1b:	ret
  42cd1c:	nop    DWORD PTR [rax+0x0]

000000000042cd20 <rotate>:
  42cd20:	mov    eax,edi
  42cd22:	mov    ecx,esi
  42cd24:	rol    eax,cl
  42cd26:	ret
  42cd27:	nop    WORD PTR [rax+rax*1+0x0]

000000000042cd30 <shift_by>:
  42cd30:	mov    eax,edi
  42cd32:	mov    ecx,esi
  42cd34:	sar    eax,cl
  42cd36:	ret
  42cd37:	nop    WORD PTR [rax+rax*1+0x0]

000000000042cd40 <is_power_of_two>:
  42cd40:	xor    eax,eax
  42cd42:	test   edi,edi
  42cd44:	je     42cd4e <is_power_of_two+0xe>
  42cd46:	lea    eax,[rdi-0x1]
  42cd49:	test   eax,edi
  42cd4b:	sete   al
  42cd4e:	ret
  42cd4f:	nop

000000000042cd50 <narrow>:
  42cd50:	mov    edx,edi
  42cd52:	movzx  eax,dh
  42cd55:	movsx  edx,dil
  42cd59:	add    eax,edx
  42cd5b:	ret
  42cd5c:	nop    DWORD PTR [rax+0x0]

000000000042cd60 <widen>:
  42cd60:	movsxd rax,edi
  42cd63:	mov    esi,esi
  42cd65:	imul   rax,rsi
  42cd69:	ret
  42cd6a:	nop    WORD PTR [rax+rax*1+0x0]

000000000042cd70 <sign>:
  42cd70:	xor    eax,eax
  42cd72:	test   rdi,rdi
  42cd75:	setg   al
  42cd78:	shr    rdi,0x3f
  42cd7c:	sub    eax,edi
  42cd7e:	ret
  42cd7f:	nop

000000000042cd80 <between>:
  42cd80:	sub    edi,0x61
  42cd83:	cmp    dil,0x19
  42cd87:	setbe  al
  42cd8a:	ret
  42cd8b:	nop    DWORD PTR [rax+rax*1+0x0]

000000000042cd90 <to_upper>:
  42cd90:	lea    edx,[rdi-0x61]
  42cd93:	lea    eax,[rdi-0x20]
  42cd96:	cmp    dl,0x1a
  42cd99:	cmovae eax,edi
  42cd9c:	ret
  42cd9d:	nop    DWORD PTR [rax]

000000000042cda0 <classify>:
  42cda0:	cmp    edi,0x1
  42cda3:	je     42cdc0 <classify+0x20>
  42cda5:	cmp    edi,0x2
  42cda8:	je     42cdd0 <classify+0x30>
  42cdaa:	xor    eax,eax
  42cdac:	cmp    edi,0x3
  42cdaf:	setne  al
  42cdb2:	lea    eax,[rax+rax*4-0x5]
  42cdb6:	ret
  42cdb7:	nop    WORD PTR [rax+rax*1+0x0]
  42cdc0:	mov    eax,0xa
  42cdc5:	ret
  42cdc6:	cs nop WORD PTR [rax+rax*1+0x0]
  42cdd0:	mov    eax,0x14
  42cdd5:	ret
  42cdd6:	cs nop WORD PTR [rax+rax*1+0x0]

000000000042cde0 <load_sum>:
  42cde0:	mov    eax,DWORD PTR [rdi]
  42cde2:	add    eax,DWORD PTR [rdi+0x4]
  42cde5:	ret
  42cde6:	cs nop WORD PTR [rax+rax*1+0x0]

000000000042cdf0 <swap>:
  42cdf0:	mov    eax,DWORD PTR [rdi]
  42cdf2:	mov    edx,DWORD PTR [rsi]
  42cdf4:	mov    DWORD PTR [rdi],edx
  42cdf6:	mov    DWORD PTR [rsi],eax
  42cdf8:	ret
  42cdf9:	nop    DWORD PTR [rax+0x0]

000000000042ce00 <add_to>:
  42ce00:	add    DWORD PTR [rdi],esi
  42ce02:	ret
  42ce03:	xchg   ax,ax
  42ce05:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042ce10 <read_field>:
  42ce10:	movzx  eax,WORD PTR [rdi+0x6]
  42ce14:	ret
  42ce15:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042ce20 <fill>:
  42ce20:	mov    BYTE PTR [rdi],sil
  42ce23:	mov    BYTE PTR [rdi+0x1],sil
  42ce27:	mov    BYTE PTR [rdi+0x2],sil
  42ce2b:	mov    BYTE PTR [rdi+0x3],sil
  42ce2f:	ret

000000000042ce30 <store_and_load>:
  42ce30:	mov    DWORD PTR [rdi],0x1
  42ce36:	mov    DWORD PTR [rsi],0x2
  42ce3c:	mov    eax,DWORD PTR [rdi]
  42ce3e:	ret
  42ce3f:	nop

000000000042ce40 <sum_to>:
  42ce40:	test   dil,dil
  42ce43:	je     42ce70 <sum_to+0x30>
  42ce45:	movzx  edi,dil
  42ce49:	mov    eax,0x1
  42ce4e:	xor    edx,edx
  42ce50:	lea    esi,[rdi+0x1]
  42ce53:	nop    DWORD PTR [rax+rax*1+0x0]
  42ce58:	mov    ecx,eax
  42ce5a:	imul   ecx,eax
  42ce5d:	add    eax,0x1
  42ce60:	add    edx,ecx
  42ce62:	cmp    esi,eax
  42ce64:	jne    42ce58 <sum_to+0x18>
  42ce66:	mov    eax,edx
  42ce68:	ret
  42ce69:	nop    DWORD PTR [rax+0x0]
  42ce70:	xor    edx,edx
  42ce72:	mov    eax,edx
  42ce74:	ret
  42ce75:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042ce80 <count_bits>:
  42ce80:	mov    eax,edi
  42ce82:	xor    edx,edx
  42ce84:	test   di,di
  42ce87:	je     42ce9c <count_bits+0x1c>
  42ce89:	nop    DWORD PTR [rax+0x0]
  42ce90:	mov    ecx,eax
  42ce92:	and    ecx,0x1
  42ce95:	add    edx,ecx
  42ce97:	shr    ax,1
  42ce9a:	jne    42ce90 <count_bits+0x10>
  42ce9c:	mov    eax,edx
  42ce9e:	ret
  42ce9f:	nop

000000000042cea0 <greatest_divisor>:
  42cea0:	and    esi,0xff
  42cea6:	movzx  eax,dil
  42ceaa:	mov    edx,esi
  42ceac:	je     42cec0 <greatest_divisor+0x20>
  42ceae:	xchg   ax,ax
  42ceb0:	mov    ecx,edx
  42ceb2:	xor    edx,edx
  42ceb4:	div    ecx
  42ceb6:	mov    eax,ecx
  42ceb8:	test   edx,edx
  42ceba:	jne    42ceb0 <greatest_divisor+0x10>
  42cebc:	mov    eax,ecx
  42cebe:	ret
  42cebf:	nop
  42cec0:	mov    ecx,eax
  42cec2:	mov    eax,ecx
  42cec4:	ret
  42cec5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042ced0 <length>:
  42ced0:	cmp    BYTE PTR [rdi],0x0
  42ced3:	je     42cef0 <length+0x20>
  42ced5:	mov    edx,0x1
  42ceda:	nop    WORD PTR [rax+rax*1+0x0]
  42cee0:	mov    rax,rdx
  42cee3:	add    rdx,0x1
  42cee7:	cmp    BYTE PTR [rdi+rdx*1-0x1],0x0
  42ceec:	jne    42cee0 <length+0x10>
  42ceee:	ret
  42ceef:	nop
  42cef0:	xor    eax,eax
  42cef2:	ret
  42cef3:	xchg   ax,ax
  42cef5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042cf00 <sum_array>:
  42cf00:	and    esi,0x7
  42cf03:	je     42cf30 <sum_array+0x30>
  42cf05:	movzx  esi,sil
  42cf09:	lea    eax,[rsi-0x1]
  42cf0c:	lea    rsi,[rdi+rax*4+0x4]
  42cf11:	xor    eax,eax
  42cf13:	nop    DWORD PTR [rax+rax*1+0x0]
  42cf18:	mov    edx,DWORD PTR [rdi]
  42cf1a:	mov    ecx,eax
  42cf1c:	xor    ecx,edx
  42cf1e:	cmp    edx,0x3
  42cf21:	cmovne eax,ecx
  42cf24:	add    rdi,0x4
  42cf28:	cmp    rdi,rsi
  42cf2b:	jne    42cf18 <sum_array+0x18>
  42cf2d:	ret
  42cf2e:	xchg   ax,ax
  42cf30:	xor    eax,eax
  42cf32:	ret
  42cf33:	xchg   ax,ax
  42cf35:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042cf40 <call_once>:
  42cf40:	sub    rsp,0x8
  42cf44:	add    edi,0x1
  42cf47:	call   40120e <ask>
  42cf4c:	add    rsp,0x8
  42cf50:	add    eax,0x1
  42cf53:	ret
  42cf54:	nop
  42cf55:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042cf60 <call_twice>:
  42cf60:	push   rbp
  42cf61:	mov    ebp,esi
  42cf63:	push   rbx
  42cf64:	sub    rsp,0x8
  42cf68:	call   40120e <ask>
  42cf6d:	mov    edi,ebp
  42cf6f:	mov    ebx,eax
  42cf71:	call   40120e <ask>
  42cf76:	add    rsp,0x8
  42cf7a:	mov    edx,eax
  42cf7c:	mov    eax,ebx
  42cf7e:	pop    rbx
  42cf7f:	pop    rbp
  42cf80:	sub    eax,edx
  42cf82:	ret
  42cf83:	xchg   ax,ax
  42cf85:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042cf90 <call_if>:
  42cf90:	cmp    edi,0x5
  42cf93:	jg     42cfa0 <call_if+0x10>
  42cf95:	ret
  42cf96:	cs nop WORD PTR [rax+rax*1+0x0]
  42cfa0:	mov    DWORD PTR [rsi],edi
  42cfa2:	mov    esi,0x7
  42cfa7:	jmp    401261 <tell>
  42cfac:	nop    DWORD PTR [rax+0x0]

000000000042cfb0 <call_last>:
  42cfb0:	lea    edi,[rdi+rdi*2]
  42cfb3:	jmp    40120e <ask>
  42cfb8:	nop    DWORD PTR [rax+rax*1+0x0]

000000000042cfc0 <average>:
  42cfc0:	movapd xmm2,xmm0
  42cfc4:	addsd  xmm0,xmm1
  42cfc8:	subsd  xmm2,xmm1
  42cfcc:	divsd  xmm0,xmm2
  42cfd0:	ret
  42cfd1:	nop    DWORD PTR [rax+0x0]
  42cfd5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042cfe0 <to_int>:
  42cfe0:	cvttsd2si eax,xmm0
  42cfe4:	ret
  42cfe5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042cff0 <from_int>:
  42cff0:	movapd xmm1,xmm0
  42cff4:	pxor   xmm0,xmm0
  42cff8:	cvtsi2sd xmm0,edi
  42cffc:	mulsd  xmm0,xmm1
  42d000:	ret
  42d001:	nop    DWORD PTR [rax+0x0]
  42d005:	data16 cs nop WORD PTR [rax+rax*1+0x0]

000000000042d010 <single>:
  42d010:	mulss  xmm0,xmm0
  42d014:	subss  xmm0,xmm1
  42d018:	ret
