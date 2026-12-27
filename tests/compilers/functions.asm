000000000040120e <ask>:
  40120e:	push   rbp
  40120f:	mov    rbp,rsp
  401212:	sub    rsp,0x10
  401216:	mov    DWORD PTR [rbp-0x4],edi
  401219:	mov    eax,DWORD PTR [rip+0x4c3e5]        # 44d604 <quiet>
  40121f:	test   eax,eax
  401221:	jne    40123c <ask+0x2e>
  401223:	mov    eax,DWORD PTR [rbp-0x4]
  401226:	mov    esi,eax
  401228:	lea    rax,[rip+0x41df9]        # 443028 <answers+0x8>
  40122f:	mov    rdi,rax
  401232:	mov    eax,0x0
  401237:	call   401040 <printf@plt>
  40123c:	mov    eax,DWORD PTR [rip+0x4c3be]        # 44d600 <asked>
  401242:	lea    edx,[rax+0x1]
  401245:	mov    DWORD PTR [rip+0x4c3b5],edx        # 44d600 <asked>
  40124b:	cdqe
  40124d:	lea    rdx,[rax*4+0x0]
  401255:	lea    rax,[rip+0x41dc4]        # 443020 <answers>
  40125c:	mov    eax,DWORD PTR [rdx+rax*1]
  40125f:	leave
  401260:	ret

0000000000401261 <tell>:
  401261:	push   rbp
  401262:	mov    rbp,rsp
  401265:	sub    rsp,0x10
  401269:	mov    DWORD PTR [rbp-0x4],edi
  40126c:	mov    DWORD PTR [rbp-0x8],esi
  40126f:	mov    eax,DWORD PTR [rip+0x4c38f]        # 44d604 <quiet>
  401275:	test   eax,eax
  401277:	jne    401295 <tell+0x34>
  401279:	mov    edx,DWORD PTR [rbp-0x8]
  40127c:	mov    eax,DWORD PTR [rbp-0x4]
  40127f:	mov    esi,eax
  401281:	lea    rax,[rip+0x41da8]        # 443030 <answers+0x10>
  401288:	mov    rdi,rax
  40128b:	mov    eax,0x0
  401290:	call   401040 <printf@plt>
  401295:	nop
  401296:	leave
  401297:	ret

0000000000440c00 <add>:
  440c00:	lea    eax,[rdi+rsi*1]
  440c03:	ret
  440c04:	nop
  440c05:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440c10 <twice_plus>:
  440c10:	lea    eax,[rdi+rdi*1+0x7]
  440c14:	ret
  440c15:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440c20 <mix>:
  440c20:	mov    eax,edi
  440c22:	xor    edi,esi
  440c24:	mov    edx,edi
  440c26:	shr    eax,0x3
  440c29:	shl    edx,0x5
  440c2c:	lea    eax,[rsi+rax*1+0x1]
  440c30:	sub    edx,edi
  440c32:	add    eax,edx
  440c34:	ret
  440c35:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440c40 <absolute>:
  440c40:	mov    eax,edi
  440c42:	neg    eax
  440c44:	cmovs  eax,edi
  440c47:	ret
  440c48:	nop    DWORD PTR [rax+rax*1+0x0]

0000000000440c50 <maximum>:
  440c50:	cmp    esi,edi
  440c52:	mov    eax,edi
  440c54:	cmovge eax,esi
  440c57:	ret
  440c58:	nop    DWORD PTR [rax+rax*1+0x0]

0000000000440c60 <clamp>:
  440c60:	cmp    edi,esi
  440c62:	mov    eax,edx
  440c64:	cmovl  edi,esi
  440c67:	cmp    edi,edx
  440c69:	cmovle eax,edi
  440c6c:	ret
  440c6d:	nop    DWORD PTR [rax]

0000000000440c70 <tenth>:
  440c70:	movsxd rax,edi
  440c73:	sar    edi,0x1f
  440c76:	imul   rax,rax,0x66666667
  440c7d:	sar    rax,0x22
  440c81:	sub    eax,edi
  440c83:	ret
  440c84:	nop
  440c85:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440c90 <unsigned_tenth>:
  440c90:	mov    eax,edi
  440c92:	mov    edx,0xcccccccd
  440c97:	imul   rax,rdx
  440c9b:	shr    rax,0x23
  440c9f:	ret

0000000000440ca0 <last_digit>:
  440ca0:	movsxd rax,edi
  440ca3:	mov    edx,edi
  440ca5:	imul   rax,rax,0x66666667
  440cac:	sar    edx,0x1f
  440caf:	sar    rax,0x22
  440cb3:	sub    eax,edx
  440cb5:	lea    edx,[rax+rax*4]
  440cb8:	mov    eax,edi
  440cba:	add    edx,edx
  440cbc:	sub    eax,edx
  440cbe:	ret
  440cbf:	nop

0000000000440cc0 <quotient>:
  440cc0:	mov    eax,edi
  440cc2:	cdq
  440cc3:	idiv   esi
  440cc5:	ret
  440cc6:	cs nop WORD PTR [rax+rax*1+0x0]

0000000000440cd0 <remainder_of>:
  440cd0:	mov    rax,rdi
  440cd3:	xor    edx,edx
  440cd5:	div    rsi
  440cd8:	mov    rax,rdx
  440cdb:	ret
  440cdc:	nop    DWORD PTR [rax+0x0]

0000000000440ce0 <eighth>:
  440ce0:	test   edi,edi
  440ce2:	lea    eax,[rdi+0x7]
  440ce5:	cmovns eax,edi
  440ce8:	sar    eax,0x3
  440ceb:	ret
  440cec:	nop    DWORD PTR [rax+0x0]

0000000000440cf0 <rotate>:
  440cf0:	mov    eax,edi
  440cf2:	mov    ecx,esi
  440cf4:	rol    eax,cl
  440cf6:	ret
  440cf7:	nop    WORD PTR [rax+rax*1+0x0]

0000000000440d00 <shift_by>:
  440d00:	mov    eax,edi
  440d02:	mov    ecx,esi
  440d04:	sar    eax,cl
  440d06:	ret
  440d07:	nop    WORD PTR [rax+rax*1+0x0]

0000000000440d10 <is_power_of_two>:
  440d10:	xor    eax,eax
  440d12:	test   edi,edi
  440d14:	je     440d1e <is_power_of_two+0xe>
  440d16:	lea    eax,[rdi-0x1]
  440d19:	test   eax,edi
  440d1b:	sete   al
  440d1e:	ret
  440d1f:	nop

0000000000440d20 <narrow>:
  440d20:	mov    edx,edi
  440d22:	movzx  eax,dh
  440d25:	movsx  edx,dil
  440d29:	add    eax,edx
  440d2b:	ret
  440d2c:	nop    DWORD PTR [rax+0x0]

0000000000440d30 <widen>:
  440d30:	movsxd rax,edi
  440d33:	mov    esi,esi
  440d35:	imul   rax,rsi
  440d39:	ret
  440d3a:	nop    WORD PTR [rax+rax*1+0x0]

0000000000440d40 <sign>:
  440d40:	xor    eax,eax
  440d42:	test   rdi,rdi
  440d45:	setg   al
  440d48:	shr    rdi,0x3f
  440d4c:	sub    eax,edi
  440d4e:	ret
  440d4f:	nop

0000000000440d50 <between>:
  440d50:	sub    edi,0x61
  440d53:	cmp    dil,0x19
  440d57:	setbe  al
  440d5a:	ret
  440d5b:	nop    DWORD PTR [rax+rax*1+0x0]

0000000000440d60 <to_upper>:
  440d60:	lea    edx,[rdi-0x61]
  440d63:	lea    eax,[rdi-0x20]
  440d66:	cmp    dl,0x1a
  440d69:	cmovae eax,edi
  440d6c:	ret
  440d6d:	nop    DWORD PTR [rax]

0000000000440d70 <classify>:
  440d70:	cmp    edi,0x1
  440d73:	je     440d90 <classify+0x20>
  440d75:	cmp    edi,0x2
  440d78:	je     440da0 <classify+0x30>
  440d7a:	xor    eax,eax
  440d7c:	cmp    edi,0x3
  440d7f:	setne  al
  440d82:	lea    eax,[rax+rax*4-0x5]
  440d86:	ret
  440d87:	nop    WORD PTR [rax+rax*1+0x0]
  440d90:	mov    eax,0xa
  440d95:	ret
  440d96:	cs nop WORD PTR [rax+rax*1+0x0]
  440da0:	mov    eax,0x14
  440da5:	ret
  440da6:	cs nop WORD PTR [rax+rax*1+0x0]

0000000000440db0 <load_sum>:
  440db0:	mov    eax,DWORD PTR [rdi]
  440db2:	add    eax,DWORD PTR [rdi+0x4]
  440db5:	ret
  440db6:	cs nop WORD PTR [rax+rax*1+0x0]

0000000000440dc0 <swap>:
  440dc0:	mov    eax,DWORD PTR [rdi]
  440dc2:	mov    edx,DWORD PTR [rsi]
  440dc4:	mov    DWORD PTR [rdi],edx
  440dc6:	mov    DWORD PTR [rsi],eax
  440dc8:	ret
  440dc9:	nop    DWORD PTR [rax+0x0]

0000000000440dd0 <add_to>:
  440dd0:	add    DWORD PTR [rdi],esi
  440dd2:	ret
  440dd3:	xchg   ax,ax
  440dd5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440de0 <read_field>:
  440de0:	movzx  eax,WORD PTR [rdi+0x6]
  440de4:	ret
  440de5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440df0 <fill>:
  440df0:	mov    BYTE PTR [rdi],sil
  440df3:	mov    BYTE PTR [rdi+0x1],sil
  440df7:	mov    BYTE PTR [rdi+0x2],sil
  440dfb:	mov    BYTE PTR [rdi+0x3],sil
  440dff:	ret

0000000000440e00 <store_and_load>:
  440e00:	mov    DWORD PTR [rdi],0x1
  440e06:	mov    DWORD PTR [rsi],0x2
  440e0c:	mov    eax,DWORD PTR [rdi]
  440e0e:	ret
  440e0f:	nop

0000000000440e10 <sum_to>:
  440e10:	test   dil,dil
  440e13:	je     440e40 <sum_to+0x30>
  440e15:	movzx  edi,dil
  440e19:	mov    eax,0x1
  440e1e:	xor    edx,edx
  440e20:	lea    esi,[rdi+0x1]
  440e23:	nop    DWORD PTR [rax+rax*1+0x0]
  440e28:	mov    ecx,eax
  440e2a:	imul   ecx,eax
  440e2d:	add    eax,0x1
  440e30:	add    edx,ecx
  440e32:	cmp    esi,eax
  440e34:	jne    440e28 <sum_to+0x18>
  440e36:	mov    eax,edx
  440e38:	ret
  440e39:	nop    DWORD PTR [rax+0x0]
  440e40:	xor    edx,edx
  440e42:	mov    eax,edx
  440e44:	ret
  440e45:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440e50 <count_bits>:
  440e50:	mov    eax,edi
  440e52:	xor    edx,edx
  440e54:	test   di,di
  440e57:	je     440e6c <count_bits+0x1c>
  440e59:	nop    DWORD PTR [rax+0x0]
  440e60:	mov    ecx,eax
  440e62:	and    ecx,0x1
  440e65:	add    edx,ecx
  440e67:	shr    ax,1
  440e6a:	jne    440e60 <count_bits+0x10>
  440e6c:	mov    eax,edx
  440e6e:	ret
  440e6f:	nop

0000000000440e70 <greatest_divisor>:
  440e70:	and    esi,0xff
  440e76:	movzx  eax,dil
  440e7a:	mov    edx,esi
  440e7c:	je     440e90 <greatest_divisor+0x20>
  440e7e:	xchg   ax,ax
  440e80:	mov    ecx,edx
  440e82:	xor    edx,edx
  440e84:	div    ecx
  440e86:	mov    eax,ecx
  440e88:	test   edx,edx
  440e8a:	jne    440e80 <greatest_divisor+0x10>
  440e8c:	mov    eax,ecx
  440e8e:	ret
  440e8f:	nop
  440e90:	mov    ecx,eax
  440e92:	mov    eax,ecx
  440e94:	ret
  440e95:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440ea0 <length>:
  440ea0:	cmp    BYTE PTR [rdi],0x0
  440ea3:	je     440ec0 <length+0x20>
  440ea5:	mov    edx,0x1
  440eaa:	nop    WORD PTR [rax+rax*1+0x0]
  440eb0:	mov    rax,rdx
  440eb3:	add    rdx,0x1
  440eb7:	cmp    BYTE PTR [rdi+rdx*1-0x1],0x0
  440ebc:	jne    440eb0 <length+0x10>
  440ebe:	ret
  440ebf:	nop
  440ec0:	xor    eax,eax
  440ec2:	ret
  440ec3:	xchg   ax,ax
  440ec5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440ed0 <sum_array>:
  440ed0:	and    esi,0x7
  440ed3:	je     440f00 <sum_array+0x30>
  440ed5:	movzx  esi,sil
  440ed9:	lea    eax,[rsi-0x1]
  440edc:	lea    rsi,[rdi+rax*4+0x4]
  440ee1:	xor    eax,eax
  440ee3:	nop    DWORD PTR [rax+rax*1+0x0]
  440ee8:	mov    edx,DWORD PTR [rdi]
  440eea:	mov    ecx,eax
  440eec:	xor    ecx,edx
  440eee:	cmp    edx,0x3
  440ef1:	cmovne eax,ecx
  440ef4:	add    rdi,0x4
  440ef8:	cmp    rdi,rsi
  440efb:	jne    440ee8 <sum_array+0x18>
  440efd:	ret
  440efe:	xchg   ax,ax
  440f00:	xor    eax,eax
  440f02:	ret
  440f03:	xchg   ax,ax
  440f05:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440f10 <call_once>:
  440f10:	sub    rsp,0x8
  440f14:	add    edi,0x1
  440f17:	call   40120e <ask>
  440f1c:	add    rsp,0x8
  440f20:	add    eax,0x1
  440f23:	ret
  440f24:	nop
  440f25:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440f30 <call_twice>:
  440f30:	push   rbp
  440f31:	mov    ebp,esi
  440f33:	push   rbx
  440f34:	sub    rsp,0x8
  440f38:	call   40120e <ask>
  440f3d:	mov    edi,ebp
  440f3f:	mov    ebx,eax
  440f41:	call   40120e <ask>
  440f46:	add    rsp,0x8
  440f4a:	mov    edx,eax
  440f4c:	mov    eax,ebx
  440f4e:	pop    rbx
  440f4f:	pop    rbp
  440f50:	sub    eax,edx
  440f52:	ret
  440f53:	xchg   ax,ax
  440f55:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440f60 <call_if>:
  440f60:	cmp    edi,0x5
  440f63:	jg     440f70 <call_if+0x10>
  440f65:	ret
  440f66:	cs nop WORD PTR [rax+rax*1+0x0]
  440f70:	mov    DWORD PTR [rsi],edi
  440f72:	mov    esi,0x7
  440f77:	jmp    401261 <tell>
  440f7c:	nop    DWORD PTR [rax+0x0]

0000000000440f80 <call_last>:
  440f80:	lea    edi,[rdi+rdi*2]
  440f83:	jmp    40120e <ask>
  440f88:	nop    DWORD PTR [rax+rax*1+0x0]

0000000000440f90 <average>:
  440f90:	movapd xmm2,xmm0
  440f94:	addsd  xmm0,xmm1
  440f98:	subsd  xmm2,xmm1
  440f9c:	divsd  xmm0,xmm2
  440fa0:	ret
  440fa1:	nop    DWORD PTR [rax+0x0]
  440fa5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440fb0 <to_int>:
  440fb0:	cvttsd2si eax,xmm0
  440fb4:	ret
  440fb5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440fc0 <from_int>:
  440fc0:	movapd xmm1,xmm0
  440fc4:	pxor   xmm0,xmm0
  440fc8:	cvtsi2sd xmm0,edi
  440fcc:	mulsd  xmm0,xmm1
  440fd0:	ret
  440fd1:	nop    DWORD PTR [rax+0x0]
  440fd5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000440fe0 <single>:
  440fe0:	mulss  xmm0,xmm0
  440fe4:	subss  xmm0,xmm1
  440fe8:	ret
  440fe9:	nop    DWORD PTR [rax+0x0]

0000000000440ff0 <smaller>:
  440ff0:	cmp    esi,edi
  440ff2:	mov    eax,edi
  440ff4:	cmovbe eax,esi
  440ff7:	ret
  440ff8:	nop    DWORD PTR [rax+rax*1+0x0]

0000000000441000 <add_saturated>:
  441000:	movzx  edx,sil
  441004:	movzx  eax,dil
  441008:	add    esi,edi
  44100a:	add    eax,edx
  44100c:	cmp    eax,0x100
  441011:	mov    eax,0xffffffff
  441016:	cmovl  eax,esi
  441019:	ret
  44101a:	nop    WORD PTR [rax+rax*1+0x0]

0000000000441020 <swap_bytes>:
  441020:	mov    eax,edi
  441022:	bswap  eax
  441024:	ret
  441025:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000441030 <swap_by_xor>:
  441030:	mov    eax,DWORD PTR [rdi+0x4]
  441033:	mov    edx,DWORD PTR [rdi]
  441035:	mov    DWORD PTR [rdi],eax
  441037:	mov    DWORD PTR [rdi+0x4],edx
  44103a:	ret
  44103b:	nop    DWORD PTR [rax+rax*1+0x0]

0000000000441040 <magnitude>:
  441040:	mov    edx,edi
  441042:	sar    edx,0x1f
  441045:	xor    edi,edx
  441047:	mov    eax,edi
  441049:	sub    eax,edx
  44104b:	ret
  44104c:	nop    DWORD PTR [rax+0x0]

0000000000441050 <count_ones>:
  441050:	mov    eax,edi
  441052:	shr    eax,1
  441054:	and    eax,0x55555555
  441059:	sub    edi,eax
  44105b:	mov    edx,edi
  44105d:	shr    edi,0x2
  441060:	and    edx,0x33333333
  441066:	and    edi,0x33333333
  44106c:	add    edx,edi
  44106e:	mov    eax,edx
  441070:	shr    eax,0x4
  441073:	add    eax,edx
  441075:	and    eax,0xf0f0f0f
  44107a:	imul   eax,eax,0x1010101
  441080:	shr    eax,0x18
  441083:	ret
  441084:	nop
  441085:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000441090 <pack>:
  441090:	movzx  esi,sil
  441094:	movzx  edx,dx
  441097:	shl    edi,0x18
  44109a:	shl    esi,0x10
  44109d:	or     esi,edx
  44109f:	mov    eax,esi
  4410a1:	or     eax,edi
  4410a3:	ret
  4410a4:	nop
  4410a5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

00000000004410b0 <seventh>:
  4410b0:	movsxd rax,edi
  4410b3:	imul   rax,rax,0xffffffff92492493
  4410ba:	shr    rax,0x20
  4410be:	add    eax,edi
  4410c0:	sar    edi,0x1f
  4410c3:	sar    eax,0x2
  4410c6:	sub    eax,edi
  4410c8:	ret
  4410c9:	nop    DWORD PTR [rax+0x0]

00000000004410d0 <weekday>:
  4410d0:	mov    edx,edi
  4410d2:	mov    eax,edi
  4410d4:	imul   rdx,rdx,0x24924925
  4410db:	shr    rdx,0x20
  4410df:	sub    eax,edx
  4410e1:	shr    eax,1
  4410e3:	add    eax,edx
  4410e5:	shr    eax,0x2
  4410e8:	lea    edx,[rax*8+0x0]
  4410ef:	sub    edx,eax
  4410f1:	mov    eax,edi
  4410f3:	sub    eax,edx
  4410f5:	ret
  4410f6:	cs nop WORD PTR [rax+rax*1+0x0]

0000000000441100 <is_leap_year>:
  441100:	xor    eax,eax
  441102:	test   dil,0x3
  441106:	jne    44111f <is_leap_year+0x1f>
  441108:	imul   di,di,0x5c29
  44110d:	mov    eax,0x1
  441112:	mov    edx,edi
  441114:	ror    dx,0x2
  441118:	cmp    dx,0x28f
  44111d:	jbe    441120 <is_leap_year+0x20>
  44111f:	ret
  441120:	ror    di,0x4
  441124:	cmp    di,0xa3
  441129:	setbe  al
  44112c:	ret
  44112d:	nop    DWORD PTR [rax]

0000000000441130 <grade>:
  441130:	mov    eax,0x4
  441135:	cmp    edi,0x59
  441138:	ja     44114e <grade+0x1e>
  44113a:	mov    eax,0x3
  44113f:	cmp    edi,0x4f
  441142:	ja     44114e <grade+0x1e>
  441144:	xor    eax,eax
  441146:	cmp    edi,0x45
  441149:	seta   al
  44114c:	add    eax,eax
  44114e:	ret
  44114f:	nop

0000000000441150 <larger>:
  441150:	maxsd  xmm0,xmm1
  441154:	ret
  441155:	data16 cs nop WORD PTR [rax+rax*1+0x0]

0000000000441160 <same_sign>:
  441160:	xor    edi,esi
  441162:	not    edi
  441164:	shr    edi,0x1f
  441167:	mov    eax,edi
  441169:	ret
  44116a:	nop    WORD PTR [rax+rax*1+0x0]

0000000000441170 <round_up>:
  441170:	lea    rax,[rdi+0xf]
  441174:	and    rax,0xfffffffffffffff0
  441178:	ret
  441179:	nop    DWORD PTR [rax+0x0]

0000000000441180 <move_point>:
  441180:	cmp    DWORD PTR [rdi+0x8],0x3
  441184:	je     441190 <move_point+0x10>
  441186:	ret
  441187:	nop    WORD PTR [rax+rax*1+0x0]
  441190:	movzx  esi,sil
  441194:	mov    DWORD PTR [rdi],esi
  441196:	add    esi,0x1
  441199:	mov    DWORD PTR [rdi+0x4],esi
  44119c:	ret
  44119d:	nop    DWORD PTR [rax]

00000000004411a0 <checksum>:
  4411a0:	movzx  eax,BYTE PTR [rdi+0x1]
  4411a4:	movzx  edx,BYTE PTR [rdi]
  4411a7:	lea    eax,[rax+rax*2]
  4411aa:	add    eax,edx
  4411ac:	movzx  edx,BYTE PTR [rdi+0x2]
  4411b0:	lea    edx,[rdx+rdx*4]
  4411b3:	add    eax,edx
  4411b5:	ret
  4411b6:	cs nop WORD PTR [rax+rax*1+0x0]

00000000004411c0 <ask_if_positive>:
  4411c0:	test   edi,edi
  4411c2:	jg     4411d0 <ask_if_positive+0x10>
  4411c4:	xor    eax,eax
  4411c6:	ret
  4411c7:	nop    WORD PTR [rax+rax*1+0x0]
  4411d0:	jmp    40120e <ask>
  4411d5:	data16 cs nop WORD PTR [rax+rax*1+0x0]

00000000004411e0 <next_power>:
  4411e0:	sub    edi,0x1
  4411e3:	mov    eax,edi
  4411e5:	shr    eax,1
  4411e7:	or     eax,edi
  4411e9:	mov    edi,eax
  4411eb:	shr    edi,0x2
  4411ee:	or     edi,eax
  4411f0:	mov    eax,edi
  4411f2:	shr    eax,0x4
  4411f5:	or     eax,edi
  4411f7:	mov    edx,eax
  4411f9:	shr    edx,0x8
  4411fc:	or     edx,eax
  4411fe:	mov    eax,edx
  441200:	shr    eax,0x10
  441203:	or     eax,edx
  441205:	add    eax,0x1
  441208:	ret
  441209:	nop    DWORD PTR [rax+0x0]

0000000000441210 <half_sum>:
  441210:	mov    eax,edi
  441212:	and    edi,esi
  441214:	xor    eax,esi
  441216:	shr    eax,1
  441218:	add    eax,edi
  44121a:	ret
  44121b:	nop    DWORD PTR [rax+rax*1+0x0]

0000000000441220 <high_product>:
  441220:	mov    esi,esi
  441222:	mov    edi,edi
  441224:	imul   rdi,rsi
  441228:	shr    rdi,0x20
  44122c:	mov    eax,edi
  44122e:	ret
